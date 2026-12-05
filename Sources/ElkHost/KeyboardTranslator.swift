import ElkCore

/// How Mac keys become Electron keys.
public enum KeyboardMode: String, CaseIterable, Sendable, Codable {
    /// Keys by position: the Electron's layout on the Mac's keys (Shift-8
    /// types the Electron's "(").
    case physical
    /// Characters as the Mac's layout types them (Shift-8 types "*"),
    /// pressing or releasing the Electron's SHIFT as each key needs. Keys
    /// that don't type characters still go by position.
    case macLayout
}

/// Turns Mac key events (macOS virtual key codes) into Electron key presses,
/// tracking what's held so releases match presses. (After MacBeeb's.)
public struct KeyboardTranslator: Sendable {
    public struct Modifiers: OptionSet, Sendable {
        public let rawValue: UInt8
        public init(rawValue: UInt8) { self.rawValue = rawValue }
        public static let shift = Modifiers(rawValue: 1 << 0)
        public static let control = Modifiers(rawValue: 1 << 1)
        public static let option = Modifiers(rawValue: 1 << 2)
        public static let command = Modifiers(rawValue: 1 << 3)
        public static let capsLock = Modifiers(rawValue: 1 << 4)
    }

    public enum Action: Equatable, Sendable {
        case key(ElkKey, down: Bool)
        /// Press and release CAPS LK (macOS reports Caps Lock as a toggle).
        case tapCapsLock
        /// Wait this long before the actions after it (and any that follow
        /// from later events), keeping them in order.
        case pause(seconds: Double)
    }

    public var mode: KeyboardMode
    /// User mappings: Mac key code -> Electron key. They win in both modes.
    public var customKeys: [UInt16: ElkKey]

    /// What each held Mac key is holding down: the key, the SHIFT state it
    /// forces, and whether it holds FUNC too (a function key).
    public struct Held: Sendable {
        public var key: ElkKey
        public var shift: Bool?
        public var function: Bool
    }
    private var held: [UInt16: Held] = [:]
    /// How long FUNC goes down before a function key's digit.
    public static let functionLead = 0.04
    /// Shift as the user holds it on the Mac.
    private var macShift = false

    public init(mode: KeyboardMode = .macLayout, customKeys: [UInt16: ElkKey] = [:]) {
        self.mode = mode
        self.customKeys = customKeys
    }

    /// What a press of `keyCode` would do: the Electron key, the SHIFT
    /// state it needs (nil: as held), and whether FUNC goes with it.
    public func translate(keyCode: UInt16, characters: String?, modifiers: Modifiers) -> Held? {
        if let key = customKeys[keyCode] {
            return Held(key: key, shift: nil, function: false)
        }
        if let digit = MacKeyMap.functionKeys[keyCode] {
            return Held(key: digit, shift: nil, function: true)
        }
        if mode == .macLayout && !modifiers.contains(.control) && !modifiers.contains(.option)
            && MacKeyMap.typesCharacter(keyCode),
           let characters, characters.count == 1, let character = characters.first,
           let typing = ElkKey.forCharacter(character), !typing.ctrl {
            // Letters follow SHIFT and CAPS LK, as on both machines.
            return Held(key: typing.key, shift: character.isLetter ? nil : typing.shift, function: false)
        }
        return MacKeyMap.physical[keyCode].map { Held(key: $0, shift: nil, function: false) }
    }

    public mutating func keyDown(keyCode: UInt16, characters: String?, modifiers: Modifiers, isRepeat: Bool) -> [Action] {
        // The Electron does its own auto-repeat.
        guard !isRepeat, held[keyCode] == nil,
              let press = translate(keyCode: keyCode, characters: characters, modifiers: modifiers) else { return [] }
        held[keyCode] = press
        var actions: [Action] = []
        if let shift = press.shift {
            actions.append(.key(.shift, down: shift))
        }
        if press.function {
            // The OS only sees FUNC with a key if it was already down when
            // that key went down: pressed together, it reads a plain digit.
            actions.append(.key(.capsLockFunc, down: true))
            actions.append(.pause(seconds: Self.functionLead))
        }
        actions.append(.key(press.key, down: true))
        return actions
    }

    public mutating func keyUp(keyCode: UInt16) -> [Action] {
        guard let press = held.removeValue(forKey: keyCode) else { return [] }
        var actions: [Action] = [.key(press.key, down: false)]
        if press.function && !held.values.contains(where: \.function) {
            actions.append(.key(.capsLockFunc, down: false))
        }
        if press.shift != nil {
            actions.append(.key(.shift, down: currentShift))
        }
        return actions
    }

    /// A modifier key (Shift, Control, Option, Command, Caps Lock) changed.
    public mutating func flagsChanged(keyCode: UInt16, modifiers: Modifiers) -> [Action] {
        let flag: Modifiers = switch keyCode {
        case 0x38, 0x3C: .shift
        case 0x3B, 0x3E: .control
        case 0x37, 0x36: .command
        case MacKeyMap.capsLock: .capsLock
        default: .option
        }
        let down = modifiers.contains(flag)

        // Each Caps Lock event is a toggle of the Mac's state.
        if flag == .capsLock && customKeys[keyCode] == nil {
            return [.tapCapsLock]
        }

        let key: ElkKey
        if let custom = customKeys[keyCode] {
            key = custom
        } else {
            guard let physical = MacKeyMap.physical[keyCode] else { return [] }
            key = physical
        }
        if key == .shift {
            macShift = down
            // A held key's SHIFT override wins until it's released.
            if held.values.contains(where: { $0.shift != nil }) { return [] }
        }
        return [.key(key, down: down)]
    }

    /// Forget everything held (e.g. when the window loses focus; the
    /// machine releases its keys separately).
    public mutating func reset() {
        held = [:]
        macShift = false
    }

    /// SHIFT as the Electron should see it now: the last held override, or
    /// the Mac's.
    private var currentShift: Bool {
        held.values.compactMap(\.shift).last ?? macShift
    }
}
