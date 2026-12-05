import ElkCore
import Foundation
#if canImport(ImageIO)
import ImageIO
#endif

/// A game the user added to the bookshelf themselves: a tape or disc image,
/// a cover, or both, and how to play it.
public struct PersonalGame: Codable, Sendable, Identifiable, Equatable, Hashable {
    /// Also the owner of its quick saves.
    public var id: UUID
    public var title: String
    public var publisher: String?
    public var year: Int?
    public var notes: String?
    /// The hardware it's played on.
    public var memory: Electron.MemoryUpgrade
    public var plus1: Bool
    public var plus3: Electron.DiscFilingSystem?
    public var start: StartMethod
    /// In the game's folder: "tape.uef", "disc.ssd".
    public var mediaFile: String?
    public var mediaSHA256: String?
    public var coverFile: String?
    public var added: Date

    public init(id: UUID = UUID(), title: String, publisher: String? = nil, year: Int? = nil, notes: String? = nil,
                memory: Electron.MemoryUpgrade = .none, plus1: Bool = false, plus3: Electron.DiscFilingSystem? = nil,
                start: StartMethod = .load, added: Date = Date()) {
        self.id = id
        self.title = title
        self.publisher = publisher
        self.year = year
        self.notes = notes
        self.memory = memory
        self.plus1 = plus1
        self.plus3 = plus3
        self.start = start
        self.added = added
    }

    /// What its file is, if it has one.
    public var mediaKind: MediaKind? {
        mediaFile.flatMap { MediaKind(path: $0) }
    }

    /// "Acorn Electron with a Plus 1 and a Plus 3".
    public var machineSummary: String {
        var parts: [String] = []
        if memory != .none { parts.append(memory == .turbo ? "a Turbo board" : "a Master RAM Board") }
        if plus1 { parts.append("a Plus 1") }
        if plus3 != nil { parts.append("a Plus 3") }
        guard !parts.isEmpty else { return "Acorn Electron" }
        let list = parts.count == 1 ? parts[0] : parts.dropLast().joined(separator: ", ") + " and " + parts.last!
        return "Acorn Electron with " + list
    }
}

/// How a game's started once its tape or disc is in.
public enum StartMethod: Codable, Sendable, Equatable, Hashable {
    /// A tape: CHAIN "" (*TAPE first if there's a disc filing system). A
    /// disc: booted, as its !BOOT has it.
    case load
    /// Types a command at the prompt, e.g. *RUN GAME.
    case type(String)
    /// Puts the tape or disc in and leaves the rest to the user.
    case insertOnly
}

/// A tape or a disc.
public enum MediaKind: String, Codable, Sendable {
    case tape, disc

    public init?(path: String) {
        let ext = (path as NSString).pathExtension.lowercased()
        if MyGames.tapeExtensions.contains(ext) {
            self = .tape
        } else if let format = Disc.ImageFormat(path: path), format != .img, format != .dos {
            self = .disc
        } else {
            return nil
        }
    }
}

public enum MyGamesError: LocalizedError, Equatable {
    case notMedia(String)
    case notAnImage(String)
    case tooLarge(String)
    case unreadable(String, String)
    case notFound
    case writeFailed(String)

    public var errorDescription: String? {
        switch self {
        case .notMedia(let name): "“\(name)” isn’t a tape or disc image MacElk can read."
        case .notAnImage(let name): "“\(name)” isn’t a picture MacElk can show."
        case .tooLarge(let name): "“\(name)” is too large."
        case .unreadable(let name, let why): "“\(name)” can’t be read: \(why)"
        case .notFound: "The game isn’t in My Games any more."
        case .writeFailed(let why): "MacElk couldn’t save the game: \(why)"
        }
    }
}

/// A tape or disc image the user's adding, read and checked.
public struct MediaFile: Sendable, Equatable {
    public var url: URL
    public var data: Data
    public var kind: MediaKind
    public var digest: String

    public var fileName: String { url.lastPathComponent }

    /// A title from the file's name: "Repton3_E.uef" is "Repton3".
    public var suggestedTitle: String {
        var name = url.deletingPathExtension().lastPathComponent
        // The archives' "_E" (Electron) suffixes.
        if let range = name.range(of: #"_[A-Z]{1,2}$"#, options: .regularExpression) {
            name.removeSubrange(range)
        }
        name = name.replacingOccurrences(of: "_", with: " ")
        return name.trimmingCharacters(in: .whitespaces)
    }

    /// The Plus 3 a disc wants (ADFS, or ADFS and ACP's DFS for a DFS
    /// disc); none for a tape.
    public var suggestedPlus3: Electron.DiscFilingSystem? {
        guard kind == .disc else { return nil }
        let format = Disc.ImageFormat(path: url.path)
        return format == .ssd || format == .dsd ? .adfsAndDFS : .adfs
    }
}

/// The user's own games, in Application Support/MacElk/My Games:
///
///     mygames.json         the index
///     <id>/tape.uef        the game's tape (or disc.ssd, its disc)
///     <id>/cover-….jpg     its cover
///
/// Files are copied in; the originals are only read. A disc's copy is
/// played and written to. (After MacBeeb's.)
public actor MyGames {
    public nonisolated let root: URL
    private var index: Index
    private let fileManager = FileManager.default

    public static let maxTapeSize: Int64 = 16 << 20
    public static let maxDiscSize: Int64 = 1 << 20
    public static let maxCoverSize: Int64 = 32 << 20
    public static let tapeExtensions: Set<String> = ["uef", "csw"]
    public static let coverExtensions: Set<String> = ["jpg", "jpeg", "png", "gif", "heic", "tif", "tiff", "webp", "bmp"]

    struct Index: Codable {
        var version = 1
        var games: [PersonalGame] = []
    }

    public init(root: URL) {
        self.root = root
        index = (try? JSONDecoder.library.decode(Index.self, from: Data(contentsOf: root.appendingPathComponent("mygames.json"))))
            ?? Index()
    }

    public static var defaultRoot: URL {
        URL.applicationSupportDirectory.appendingPathComponent("MacElk/My Games", isDirectory: true)
    }

    /// In the order they were added.
    public var games: [PersonalGame] { index.games }

    public func game(id: UUID) -> PersonalGame? {
        index.games.first { $0.id == id }
    }

    private func folder(_ id: UUID) -> URL {
        root.appendingPathComponent(id.uuidString, isDirectory: true)
    }

    public nonisolated func mediaURL(_ game: PersonalGame) -> URL? {
        game.mediaFile.map { root.appendingPathComponent(game.id.uuidString).appendingPathComponent($0) }
    }

    public nonisolated func coverURL(_ game: PersonalGame) -> URL? {
        game.coverFile.map { root.appendingPathComponent(game.id.uuidString).appendingPathComponent($0) }
    }

    // MARK: Checking files

    public nonisolated static func isMediaName(_ url: URL) -> Bool {
        MediaKind(path: url.path) != nil
    }

    public nonisolated static func isCoverName(_ url: URL) -> Bool {
        coverExtensions.contains(url.pathExtension.lowercased())
    }

    /// Reads a tape (UEF, CSW) or disc image (ADFS, DFS) and checks MacElk
    /// can play it.
    public nonisolated static func readMedia(at url: URL) throws -> MediaFile {
        let name = url.lastPathComponent
        guard let kind = MediaKind(path: url.path) else { throw MyGamesError.notMedia(name) }
        let data = try read(url, limit: kind == .tape ? maxTapeSize : maxDiscSize)
        let bytes = [UInt8](data)
        let readable: Bool
        switch kind {
        case .tape:
            readable = url.pathExtension.lowercased() == "csw" ? (try? CSW.tape(bytes)) != nil : (try? UEF.tape(bytes)) != nil
        case .disc:
            readable = (try? Disc.fromImage(bytes, named: url.path)) != nil
        }
        guard readable else { throw MyGamesError.notMedia(name) }
        return MediaFile(url: url, data: data, kind: kind, digest: ElkLibrary.sha256(data))
    }

    /// Checks a picture can be shown.
    public nonisolated static func checkCover(at url: URL) throws -> Data {
        let name = url.lastPathComponent
        guard isCoverName(url) else { throw MyGamesError.notAnImage(name) }
        let data = try read(url, limit: maxCoverSize)
        #if canImport(ImageIO)
        guard let source = CGImageSourceCreateWithData(data as CFData, nil), CGImageSourceGetCount(source) > 0,
              CGImageSourceCreateImageAtIndex(source, 0, nil) != nil else {
            throw MyGamesError.notAnImage(name)
        }
        #endif
        return data
    }

    private nonisolated static func read(_ url: URL, limit: Int64) throws -> Data {
        let name = url.lastPathComponent
        let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
        guard values?.isRegularFile == true else { throw MyGamesError.unreadable(name, "it isn’t a file.") }
        guard Int64(values?.fileSize ?? 0) <= limit else { throw MyGamesError.tooLarge(name) }
        do {
            return try Data(contentsOf: url)
        } catch {
            throw MyGamesError.unreadable(name, error.localizedDescription)
        }
    }

    /// Groups dropped files into games: each tape or disc image is a game,
    /// with the picture of the same name (elite.uef and elite.jpg) as its
    /// cover, or the only picture if there's one image and one picture.
    /// Pictures left over are games without tapes or discs, for now.
    public nonisolated static func group(_ urls: [URL]) -> [(media: URL?, cover: URL?)] {
        let media = urls.filter(isMediaName)
        var covers = urls.filter(isCoverName)
        if media.count == 1 && covers.count == 1 {
            return [(media[0], covers[0])]
        }
        func stem(_ url: URL) -> String { url.deletingPathExtension().lastPathComponent.lowercased() }
        var result: [(media: URL?, cover: URL?)] = []
        for file in media {
            let cover = covers.firstIndex { stem($0) == stem(file) }.map { covers.remove(at: $0) }
            result.append((file, cover))
        }
        result += covers.map { (nil, $0) }
        return result
    }

    // MARK: Changing

    /// Adds a game, copying in its tape or disc and its cover (either may
    /// come later).
    @discardableResult
    public func add(_ game: PersonalGame, media: MediaFile?, cover: URL?) throws -> PersonalGame {
        var game = game
        do {
            try fileManager.createDirectory(at: folder(game.id), withIntermediateDirectories: true)
            if let media { try copyMedia(media, into: &game) }
            if let cover { try copyCover(cover, into: &game) }
        } catch let error as MyGamesError {
            try? fileManager.removeItem(at: folder(game.id))
            throw error
        } catch {
            try? fileManager.removeItem(at: folder(game.id))
            throw MyGamesError.writeFailed(error.localizedDescription)
        }
        index.games.removeAll { $0.id == game.id }
        index.games.append(game)
        try save()
        return game
    }

    /// Changes a game's details (not its files).
    public func update(_ changed: PersonalGame) throws {
        guard let i = index.games.firstIndex(where: { $0.id == changed.id }) else { throw MyGamesError.notFound }
        var game = changed
        game.mediaFile = index.games[i].mediaFile
        game.mediaSHA256 = index.games[i].mediaSHA256
        game.coverFile = index.games[i].coverFile
        index.games[i] = game
        try save()
    }

    /// Gives a game a tape or disc, or a new one.
    @discardableResult
    public func setMedia(_ media: MediaFile, for id: UUID) throws -> PersonalGame {
        guard let i = index.games.firstIndex(where: { $0.id == id }) else { throw MyGamesError.notFound }
        var game = index.games[i]
        let old = mediaURL(game)
        do {
            try copyMedia(media, into: &game)
        } catch let error as MyGamesError {
            throw error
        } catch {
            throw MyGamesError.writeFailed(error.localizedDescription)
        }
        if let old, old != mediaURL(game) { try? fileManager.removeItem(at: old) }
        index.games[i] = game
        try save()
        return game
    }

    /// Gives a game a cover, or a new one.
    @discardableResult
    public func setCover(_ url: URL, for id: UUID) throws -> PersonalGame {
        guard let i = index.games.firstIndex(where: { $0.id == id }) else { throw MyGamesError.notFound }
        var game = index.games[i]
        let old = coverURL(game)
        do {
            try copyCover(url, into: &game)
        } catch let error as MyGamesError {
            throw error
        } catch {
            throw MyGamesError.writeFailed(error.localizedDescription)
        }
        if let old, old != coverURL(game) { try? fileManager.removeItem(at: old) }
        index.games[i] = game
        try save()
        return game
    }

    /// Deletes a game and MacElk's copies of its files (never the
    /// originals). Its quick saves are kept.
    public func remove(id: UUID) throws {
        index.games.removeAll { $0.id == id }
        try save()
        try? fileManager.removeItem(at: folder(id))
    }

    /// Forgets files that have gone from the game's folder.
    public func reconcile() throws {
        var changed = false
        for i in index.games.indices {
            if let url = mediaURL(index.games[i]), !fileManager.fileExists(atPath: url.path) {
                index.games[i].mediaFile = nil
                index.games[i].mediaSHA256 = nil
                changed = true
            }
            if let url = coverURL(index.games[i]), !fileManager.fileExists(atPath: url.path) {
                index.games[i].coverFile = nil
                changed = true
            }
        }
        if changed { try save() }
    }

    private func copyMedia(_ media: MediaFile, into game: inout PersonalGame) throws {
        let name = "\(media.kind.rawValue).\(media.url.pathExtension.lowercased())"
        let url = folder(game.id).appendingPathComponent(name)
        try fileManager.createDirectory(at: folder(game.id), withIntermediateDirectories: true)
        try media.data.write(to: url, options: .atomic)
        guard (try? ElkLibrary.sha256(Data(contentsOf: url))) == media.digest else {
            throw MyGamesError.writeFailed("the copy of “\(media.fileName)” didn’t match the original.")
        }
        game.mediaFile = name
        game.mediaSHA256 = media.digest
    }

    private func copyCover(_ source: URL, into game: inout PersonalGame) throws {
        let data = try Self.checkCover(at: source)
        // A new name each time, so nothing shows a cached old cover.
        let name = "cover-\(UUID().uuidString.prefix(8)).\(source.pathExtension.lowercased())"
        try fileManager.createDirectory(at: folder(game.id), withIntermediateDirectories: true)
        try data.write(to: folder(game.id).appendingPathComponent(name), options: .atomic)
        game.coverFile = name
    }

    private func save() throws {
        do {
            try fileManager.createDirectory(at: root, withIntermediateDirectories: true)
            try JSONEncoder.library.encode(index).write(to: root.appendingPathComponent("mygames.json"), options: .atomic)
        } catch {
            throw MyGamesError.writeFailed(error.localizedDescription)
        }
    }
}
