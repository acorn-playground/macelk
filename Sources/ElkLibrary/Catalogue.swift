import ElkCore
import Foundation

/// The Electron Top 20: the Game Library's shelf, as voted for by the retro
/// community for The Lairds Lair. Bundled data (Data/top20.json), with the
/// games' tapes and covers bundled too, so every game on the shelf is
/// ready to play. (After MacBeeb's BBC Micro Classics, which ships no
/// games.)
public struct Catalogue: Codable, Sendable {
    public var version: Int
    /// "The Electron Top 20".
    public var title: String
    /// "Voted for by the retro community, from The Lairds Lair".
    public var subtitle: String
    /// Where the list comes from, to credit on the shelf.
    public var source: Source
    /// The top 20, in rank order (number 1 first).
    public var games: [CuratedGame]

    /// The bundled catalogue.
    public static let top20: Catalogue = {
        guard let url = ElkLibrary.bundle.url(forResource: "top20", withExtension: "json", subdirectory: "Data"),
              let data = try? Data(contentsOf: url) else {
            fatalError("MacElk: the Game Library's catalogue is missing from the bundle")
        }
        do {
            return try Catalogue(data: data)
        } catch {
            fatalError("MacElk: the Game Library's catalogue is unreadable: \(error)")
        }
    }()

    public init(data: Data) throws {
        self = try JSONDecoder().decode(Catalogue.self, from: data)
        games.sort { $0.rank < $1.rank }
    }

    public init(version: Int = 1, title: String, subtitle: String, source: Source, games: [CuratedGame]) {
        self.version = version
        self.title = title
        self.subtitle = subtitle
        self.source = source
        self.games = games.sorted { $0.rank < $1.rank }
    }

    public func game(id: String) -> CuratedGame? {
        games.first { $0.id == id }
    }

    /// The list's source: who made it, and where to see it.
    public struct Source: Codable, Sendable, Hashable {
        /// "The Lairds Lair".
        public var name: String
        /// The video the list comes from.
        public var url: URL
        /// The credit under the shelf.
        public var credit: String
    }
}

/// One of the top 20, with its tape in the bundle.
public struct CuratedGame: Codable, Sendable, Identifiable, Hashable {
    /// Stable, independent of the title: "elite", "repton-3".
    public let id: String
    /// 1...20.
    public let rank: Int
    public let title: String
    public let publisher: String?
    public let year: Int?
    public let authors: String?
    public let description: String
    /// The tape's name in the bundle's Tapes folder.
    public let tapeFile: String
    /// What's typed to load it, if not CHAIN "".
    public let command: String?
    /// Anything a player needs to know to get it going ("Press Space at
    /// the title screen and the rest of the game loads").
    public let tip: String?
    public let machine: MachineRequirement

    /// The cover's name in the bundle (Covers/<id>.jpg).
    public var artworkAssetName: String { id }

    /// What's typed to load it.
    public var loadCommand: String { command ?? "CHAIN \"\"" }
}

/// The machine a game's set up for when it's played: an Electron as it
/// came, unless the game needs more.
public struct MachineRequirement: Codable, Sendable, Hashable {
    public let memory: Electron.MemoryUpgrade
    public let plus1: Bool
    public let plus3: Electron.DiscFilingSystem?
    /// For people: "Acorn Electron".
    public let summary: String
    /// Hardware it can use but doesn't need, for people: "A Plus 1 adds
    /// joystick control".
    public let optional: String?

    enum CodingKeys: CodingKey {
        case memory, plus1, plus3, summary, optional
    }

    public init(memory: Electron.MemoryUpgrade = .none, plus1: Bool = false, plus3: Electron.DiscFilingSystem? = nil,
                summary: String = "Acorn Electron", optional: String? = nil) {
        self.memory = memory
        self.plus1 = plus1
        self.plus3 = plus3
        self.summary = summary
        self.optional = optional
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        memory = try c.decodeIfPresent(Electron.MemoryUpgrade.self, forKey: .memory) ?? .none
        plus1 = try c.decodeIfPresent(Bool.self, forKey: .plus1) ?? false
        plus3 = try c.decodeIfPresent(Electron.DiscFilingSystem.self, forKey: .plus3)
        summary = try c.decodeIfPresent(String.self, forKey: .summary) ?? "Acorn Electron"
        optional = try c.decodeIfPresent(String.self, forKey: .optional)
    }
}

public enum ElkLibrary {
    /// The resource bundle. In an app it's in Contents/Resources (SwiftPM's
    /// Bundle.module only looks next to the executable, which codesign
    /// won't accept); elsewhere, Bundle.module finds it.
    public static let bundle: Bundle = {
        let name = "macelk_ElkLibrary.bundle"
        if let url = Bundle.main.resourceURL?.appendingPathComponent(name),
           let bundle = Bundle(url: url) {
            return bundle
        }
        return Bundle.module
    }()

    /// A game's bundled cover, if it has one.
    public static func coverURL(for game: CuratedGame) -> URL? {
        bundle.url(forResource: game.artworkAssetName, withExtension: "jpg", subdirectory: "Covers")
    }

    /// A game's bundled tape, if it's there. A game whose tape isn't in the
    /// bundle is still on the shelf, but can't be played.
    public static func tapeURL(for game: CuratedGame) -> URL? {
        let name = game.tapeFile as NSString
        return bundle.url(forResource: name.deletingPathExtension, withExtension: name.pathExtension, subdirectory: "Tapes")
    }
}
