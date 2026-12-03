import ElkCore
import ElkHost
import Foundation
import Observation

/// What game controllers do, shared by all windows and saved.
@MainActor
@Observable
final class GamepadSettings {
    static let shared = GamepadSettings()

    var mode: GamepadMode {
        didSet { UserDefaults.standard.set(mode.rawValue, forKey: Self.modeKey) }
    }

    /// Electron keys by `GamepadButton` raw value.
    private(set) var keys: [String: UInt8] {
        didSet {
            if let data = try? JSONEncoder().encode(keys) {
                UserDefaults.standard.set(data, forKey: Self.keysKey)
            }
        }
    }

    /// The buttons held on the first controller, so the settings can show
    /// which is which.
    var held: Set<GamepadButton> = []

    private static let modeKey = "MacElkGamepadMode"
    private static let keysKey = "MacElkGamepadKeys"

    /// Keys mode's defaults: the cursor keys, with Space, Return and the
    /// keys many Electron games use (Z, X, :, /).
    static let defaultKeys: [GamepadButton: ElkKey] = [
        .up: .up, .down: .down, .left: .left, .right: .right,
        .a: .space, .b: .returnKey, .x: .z, .y: .x,
        .leftShoulder: .colon, .rightShoulder: .slash, .menu: .escape,
    ]

    private init() {
        let defaults = UserDefaults.standard
        mode = defaults.string(forKey: Self.modeKey).flatMap(GamepadMode.init(rawValue:)) ?? .joystick
        keys = defaults.data(forKey: Self.keysKey).flatMap { try? JSONDecoder().decode([String: UInt8].self, from: $0) }
            ?? Dictionary(uniqueKeysWithValues: Self.defaultKeys.map { ($0.key.rawValue, $0.value.rawValue) })
    }

    func key(for button: GamepadButton) -> ElkKey? {
        keys[button.rawValue].map(ElkKey.init(rawValue:))
    }

    func setKey(_ key: ElkKey?, for button: GamepadButton) {
        keys[button.rawValue] = key?.rawValue
    }

    func reset() {
        mode = .joystick
        keys = Dictionary(uniqueKeysWithValues: Self.defaultKeys.map { ($0.key.rawValue, $0.value.rawValue) })
    }

    var mapping: [GamepadButton: ElkKey] {
        var map: [GamepadButton: ElkKey] = [:]
        for button in GamepadButton.allCases {
            map[button] = key(for: button)
        }
        return map
    }
}

extension GamepadMode: Identifiable {
    public var id: Self { self }

    var name: String {
        switch self {
        case .joystick: "Joystick (through a Plus 1)"
        case .keys: "Keys"
        }
    }
}

extension GamepadButton: Identifiable {
    public var id: Self { self }

    var name: String {
        switch self {
        case .up: "Up"
        case .down: "Down"
        case .left: "Left"
        case .right: "Right"
        case .a: "A"
        case .b: "B"
        case .x: "X"
        case .y: "Y"
        case .leftShoulder: "Left Shoulder"
        case .rightShoulder: "Right Shoulder"
        case .leftTrigger: "Left Trigger"
        case .rightTrigger: "Right Trigger"
        case .leftStickButton: "Left Stick Button"
        case .rightStickButton: "Right Stick Button"
        case .menu: "Menu"
        case .options: "Options"
        }
    }
}
