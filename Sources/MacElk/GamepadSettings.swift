import ElkCore
import ElkHost
import Foundation
import Observation

/// What game controllers do, shared by all windows and saved: for all
/// games, and for each game (by controls ID, as `KeyboardSettings`), whose
/// settings win while it's in. After MacBeeb's.
@MainActor
@Observable
final class GamepadSettings {
    static let shared = GamepadSettings()

    struct Config: Codable, Equatable {
        /// nil: as for all games.
        var mode: GamepadMode?
        /// Electron keys by `GamepadButton` raw value.
        var keys: [String: UInt8] = [:]

        var isEmpty: Bool { mode == nil && keys.isEmpty }

        func key(for button: GamepadButton) -> ElkKey? {
            keys[button.rawValue].map(ElkKey.init(rawValue:))
        }
    }

    /// For all games.
    private(set) var config: Config {
        didSet { KeyboardSettings.save(config, Self.configKey) }
    }

    /// Each game's own, by controls ID.
    private(set) var gameConfigs: [String: Config] {
        didSet { KeyboardSettings.save(gameConfigs, Self.gameConfigsKey) }
    }

    /// The buttons held on the first controller, so the settings can show
    /// which is which.
    var held: Set<GamepadButton> = []

    private static let modeKey = "MacElkGamepadMode"
    private static let keysKey = "MacElkGamepadKeys"
    private static let gameConfigsKey = "MacElkGameGamepads"
    private static let configKey = "MacElkGamepad"

    /// Keys mode's defaults: the cursor keys, with Space, Return and the
    /// keys many Electron games use (Z, X, :, /).
    static let defaultKeys: [GamepadButton: ElkKey] = [
        .up: .up, .down: .down, .left: .left, .right: .right,
        .a: .space, .b: .returnKey, .x: .z, .y: .x,
        .leftShoulder: .colon, .rightShoulder: .slash, .menu: .escape,
    ]

    static var defaultConfig: Config {
        Config(mode: .joystick, keys: Dictionary(uniqueKeysWithValues: defaultKeys.map { ($0.key.rawValue, $0.value.rawValue) }))
    }

    private init() {
        let defaults = UserDefaults.standard
        if let saved = KeyboardSettings.load(Config.self, Self.configKey) {
            config = saved
        } else {
            // 1.0's settings, from before games had their own.
            var config = Self.defaultConfig
            if let mode = defaults.string(forKey: Self.modeKey).flatMap(GamepadMode.init(rawValue:)) {
                config.mode = mode
            }
            if let keys = KeyboardSettings.load([String: UInt8].self, Self.keysKey) {
                config.keys = keys
            }
            self.config = config
        }
        gameConfigs = KeyboardSettings.load([String: Config].self, Self.gameConfigsKey) ?? [:]
    }

    /// The settings for `game` alone, or (nil) for all games.
    func config(for game: String?) -> Config {
        game.map { gameConfigs[$0] ?? Config() } ?? config
    }

    func setMode(_ mode: GamepadMode?, game: String? = nil) {
        var config = config(for: game)
        config.mode = game == nil ? mode ?? .joystick : mode
        setConfig(config, game: game)
    }

    /// Puts `key` on `button` (nil: none, or for a game, as for all games).
    func setKey(_ key: ElkKey?, for button: GamepadButton, game: String? = nil) {
        var config = config(for: game)
        config.keys[button.rawValue] = key?.rawValue
        setConfig(config, game: game)
    }

    func reset(game: String? = nil) {
        setConfig(game == nil ? Self.defaultConfig : Config(), game: game)
    }

    private func setConfig(_ new: Config, game: String?) {
        if let game {
            gameConfigs[game] = new.isEmpty ? nil : new
        } else {
            config = new
        }
    }

    /// The mode and keys for a controller with `game` (a controls ID) in.
    func mapping(game: String?) -> (mode: GamepadMode, keys: [GamepadButton: ElkKey]) {
        let own = game.flatMap { gameConfigs[$0] }
        var keys: [GamepadButton: ElkKey] = [:]
        for button in GamepadButton.allCases {
            keys[button] = own?.key(for: button) ?? config.key(for: button)
        }
        return (own?.mode ?? config.mode ?? .joystick, keys)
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
