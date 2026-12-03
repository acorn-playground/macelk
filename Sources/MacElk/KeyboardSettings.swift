import ElkCore
import ElkHost
import Foundation
import Observation

/// How Mac keys become Electron keys, shared by all windows and saved: the
/// mode, and keys the user has assigned.
@MainActor
@Observable
final class KeyboardSettings {
    static let shared = KeyboardSettings()

    /// A Mac key the user has assigned to an Electron key.
    struct Mapping: Codable, Hashable, Identifiable {
        /// macOS virtual key code.
        var keyCode: UInt16
        /// The Mac key's name when it was recorded, e.g. "F13" or "§".
        var macKeyName: String
        var elkKey: UInt8

        var id: UInt16 { keyCode }
        var key: ElkKey { ElkKey(rawValue: elkKey) }
    }

    var mode: KeyboardMode {
        didSet { UserDefaults.standard.set(mode.rawValue, forKey: Self.modeKey) }
    }

    /// Sorted by Mac key name.
    private(set) var mappings: [Mapping] {
        didSet {
            if let data = try? JSONEncoder().encode(mappings) {
                UserDefaults.standard.set(data, forKey: Self.mappingsKey)
            }
        }
    }

    private static let modeKey = "MacElkKeyboardMode"
    private static let mappingsKey = "MacElkKeyMappings"

    private init() {
        let defaults = UserDefaults.standard
        mode = defaults.string(forKey: Self.modeKey).flatMap(KeyboardMode.init(rawValue:)) ?? .macLayout
        mappings = defaults.data(forKey: Self.mappingsKey)
            .flatMap { try? JSONDecoder().decode([Mapping].self, from: $0) } ?? []
    }

    func setMapping(keyCode: UInt16, macKeyName: String, to key: ElkKey) {
        var list = mappings.filter { $0.keyCode != keyCode }
        list.append(Mapping(keyCode: keyCode, macKeyName: macKeyName, elkKey: key.rawValue))
        list.sort { $0.macKeyName.localizedStandardCompare($1.macKeyName) == .orderedAscending }
        mappings = list
    }

    func removeMapping(keyCode: UInt16) {
        mappings.removeAll { $0.keyCode == keyCode }
    }

    func removeAllMappings() {
        mappings = []
    }

    func translator() -> KeyboardTranslator {
        KeyboardTranslator(mode: mode, customKeys: Dictionary(mappings.map { ($0.keyCode, $0.key) }) { _, last in last })
    }

    /// A name for a Mac key: by its key code, or the character it types.
    static func name(keyCode: UInt16, characters: String?) -> String {
        if let name = MacKeyMap.names[keyCode] {
            return name
        }
        if let characters = characters?.uppercased(),
           let scalar = characters.unicodeScalars.first, !CharacterSet.controlCharacters.contains(scalar) {
            return characters
        }
        return "Key \(keyCode)"
    }
}

extension KeyboardMode: Identifiable {
    public var id: Self { self }

    var name: String {
        switch self {
        case .physical: "Electron layout (by key position)"
        case .macLayout: "Mac layout (by character typed)"
        }
    }
}

extension ElkKey {
    /// The keys, for menus, with their names.
    static let named: [(name: String, key: ElkKey)] = {
        var list: [(String, ElkKey)] = [
            ("Escape", .escape), ("Return", .returnKey), ("Delete", .delete), ("Copy", .copy), ("Space", .space),
            ("Shift", .shift), ("Ctrl", .ctrl), ("Caps Lk/Func", .capsLockFunc),
            ("← (Left)", .left), ("→ (Right)", .right), ("↑ (Up)", .up), ("↓ (Down)", .down),
            ("- =", .minus), ("; +", .semicolon), (": *", .colon), (", <", .comma), (". >", .stop), ("/ ?", .slash),
            ("Break", .breakKey),
        ]
        for (i, key) in ([.digit0] + ElkKey.digits).enumerated() {
            list.append(("\(i)", key))
        }
        for (i, key) in ElkKey.letters.enumerated() {
            list.append((String(UnicodeScalar(UInt8(65 + i))), key))
        }
        return list
    }()

    var displayName: String {
        Self.named.first { $0.key == self }?.name ?? "Key \(rawValue)"
    }
}
