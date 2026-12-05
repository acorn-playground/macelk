import ElkCore
import ElkHost
import Foundation
import Observation

/// How Mac keys become Electron keys, shared by all windows and saved: the
/// mode, and keys the user has assigned.
///
/// Custom keys apply to every game, and a game can have keys of its own (its
/// controls), which win while it's in: kept by `MachineController.controlsID`
/// (a Game Library game, else the disc in drive 0, else the tape). After
/// MacBeeb's, which keeps them by disc.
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

    /// For all games, sorted by Mac key name.
    private(set) var mappings: [Mapping] {
        didSet { Self.save(mappings, Self.mappingsKey) }
    }

    /// Each game's own keys, by its controls ID, sorted as `mappings`.
    private(set) var gameMappings: [String: [Mapping]] {
        didSet { Self.save(gameMappings, Self.gameMappingsKey) }
    }

    /// The names of the games with controls of their own, by controls ID,
    /// for the settings' game picker.
    private(set) var gameNames: [String: String] {
        didSet { Self.save(gameNames, Self.gameNamesKey) }
    }

    /// The game whose keys (and gamepad settings) the settings are showing
    /// (nil: all games'). Set by Machine > Controls for This Game.
    var editingGame: String?

    private static let modeKey = "MacElkKeyboardMode"
    private static let mappingsKey = "MacElkKeyMappings"
    private static let gameMappingsKey = "MacElkGameKeyMappings"
    private static let gameNamesKey = "MacElkGameNames"

    static func save(_ value: some Encodable, _ key: String) {
        if let data = try? JSONEncoder().encode(value) {
            UserDefaults.standard.set(data, forKey: key)
        }
    }

    static func load<T: Decodable>(_ type: T.Type, _ key: String) -> T? {
        UserDefaults.standard.data(forKey: key).flatMap { try? JSONDecoder().decode(T.self, from: $0) }
    }

    private init() {
        let defaults = UserDefaults.standard
        mode = defaults.string(forKey: Self.modeKey).flatMap(KeyboardMode.init(rawValue:)) ?? .macLayout
        mappings = Self.load([Mapping].self, Self.mappingsKey) ?? []
        gameMappings = Self.load([String: [Mapping]].self, Self.gameMappingsKey) ?? [:]
        gameNames = Self.load([String: String].self, Self.gameNamesKey) ?? [:]
    }

    /// The keys for `game` alone, or (nil) for all games.
    func mappings(for game: String?) -> [Mapping] {
        game.map { gameMappings[$0] ?? [] } ?? mappings
    }

    func setMapping(keyCode: UInt16, macKeyName: String, to key: ElkKey, game: String? = nil) {
        var list = mappings(for: game).filter { $0.keyCode != keyCode }
        list.append(Mapping(keyCode: keyCode, macKeyName: macKeyName, elkKey: key.rawValue))
        list.sort { $0.macKeyName.localizedStandardCompare($1.macKeyName) == .orderedAscending }
        setMappings(list, game: game)
    }

    func removeMapping(keyCode: UInt16, game: String? = nil) {
        setMappings(mappings(for: game).filter { $0.keyCode != keyCode }, game: game)
    }

    func removeAllMappings(game: String? = nil) {
        setMappings([], game: game)
    }

    private func setMappings(_ list: [Mapping], game: String?) {
        if let game {
            gameMappings[game] = list.isEmpty ? nil : list
        } else {
            mappings = list
        }
    }

    /// Remembers what to call a game in the settings.
    func noteName(_ name: String?, for game: String?) {
        guard let game, let name, gameNames[game] != name else { return }
        gameNames[game] = name
    }

    /// What to call a game: its name when it was noted, or its file's.
    func name(of game: String) -> String {
        if let name = gameNames[game] {
            return name
        }
        let path = game.split(separator: ":", maxSplits: 1).last.map(String.init) ?? game
        return URL(fileURLWithPath: path).lastPathComponent
    }

    /// A translator set up with the current mode and mappings, and those of
    /// `game` (a controls ID) on top.
    func translator(game: String? = nil) -> KeyboardTranslator {
        let keys = (mappings + (game.flatMap { gameMappings[$0] } ?? [])).map { ($0.keyCode, $0.key) }
        return KeyboardTranslator(mode: mode, customKeys: Dictionary(keys) { _, last in last })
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
