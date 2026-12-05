import ElkCore
#if canImport(CryptoKit)
import CryptoKit
#endif
import Foundation

/// What a quick save is: whose it is and when. Written last, so a snapshot
/// without one was never finished.
public struct SnapshotManifest: Codable, Sendable, Equatable, Identifiable {
    public static let currentFormat = 1

    public var format = Self.currentFormat
    /// The core's snapshot version (Electron.Snapshot.currentVersion).
    public var coreVersion: Int
    public var id: UUID
    /// The game the history belongs to: a top 20 game's ID ("elite"), or
    /// one of My Games' IDs.
    public var owner: String
    /// The top 20 game, if it's one.
    public var gameID: String?
    /// What to call it: the game's name.
    public var title: String
    /// Whether the game plays from a tape or a disc.
    public var mediaKind: MediaKind?
    public var created: Date
    /// Increases with each save for an owner.
    public var sequence: Int
    public var stateFile = "state.\(SaveStateFile.fileExtension)"
    public var stateSHA256: String
    public var stateByteCount: Int
    public var thumbnailFile: String?

    public init(id: UUID = UUID(), owner: String, gameID: String?, title: String, mediaKind: MediaKind?,
                created: Date = Date(), sequence: Int = 0) {
        coreVersion = Electron.Snapshot.currentVersion
        self.id = id
        self.owner = owner
        self.gameID = gameID
        self.title = title
        self.mediaKind = mediaKind
        self.created = created
        self.sequence = sequence
        stateSHA256 = ""
        stateByteCount = 0
    }
}

public enum SnapshotError: LocalizedError, Equatable {
    case notFound
    case damaged
    case incompatible(String)
    case writeFailed(String)

    public var errorDescription: String? {
        switch self {
        case .notFound: "The snapshot can’t be found. It may have been deleted."
        case .damaged: "The snapshot is damaged and can’t be restored."
        case .incompatible(let why): "The snapshot can’t be restored: \(why)"
        case .writeFailed(let why): "The snapshot couldn’t be saved: \(why)"
        }
    }
}

/// Quick saves: up to `limit` complete machine states per game, newest
/// first, in Application Support/MacElk/Snapshots:
///
///     <owner>/<snapshot id>/manifest.json, state.elkstate, thumbnail.png
///
/// A save is written to a ".partial-" folder, checked, then renamed into
/// place; only then does the oldest beyond the limit go. Leftover partial
/// folders (from a crash) are cleared out. A state holds the tape and discs
/// as they were, so restoring one needs nothing else. (After MacBeeb's.)
public actor SnapshotStore {
    public nonisolated let root: URL
    public nonisolated let limit: Int
    private let fileManager = FileManager.default

    public init(root: URL, limit: Int = 5) {
        self.root = root
        self.limit = limit
    }

    public static var defaultRoot: URL {
        URL.applicationSupportDirectory.appendingPathComponent("MacElk/Snapshots", isDirectory: true)
    }

    private func folder(_ owner: String) -> URL {
        root.appendingPathComponent(owner, isDirectory: true)
    }

    /// Saves a state, then trims the history to the limit. Returns the
    /// history, newest first.
    @discardableResult
    public func save(_ state: SaveStateFile, thumbnailPNG: Data?, manifest draft: SnapshotManifest) throws -> [SnapshotManifest] {
        let ownerFolder = folder(draft.owner)
        let existing = history(owner: draft.owner)
        var manifest = draft
        manifest.sequence = (existing.first?.sequence ?? 0) + 1
        let partial = ownerFolder.appendingPathComponent(".partial-\(manifest.id.uuidString)", isDirectory: true)
        let final = ownerFolder.appendingPathComponent(manifest.id.uuidString, isDirectory: true)
        do {
            try fileManager.createDirectory(at: partial, withIntermediateDirectories: true)
            let data = try state.data()
            let stateURL = partial.appendingPathComponent(manifest.stateFile)
            try data.write(to: stateURL, options: .atomic)
            // Read back what's on disc before it counts.
            guard let written = try? Data(contentsOf: stateURL), written == data else {
                throw SnapshotError.writeFailed("it didn’t read back as written")
            }
            manifest.stateSHA256 = ElkLibrary.sha256(data)
            manifest.stateByteCount = data.count
            if let thumbnailPNG {
                manifest.thumbnailFile = "thumbnail.png"
                try thumbnailPNG.write(to: partial.appendingPathComponent("thumbnail.png"), options: .atomic)
            }
            try JSONEncoder.library.encode(manifest).write(to: partial.appendingPathComponent("manifest.json"), options: .atomic)
            try fileManager.moveItem(at: partial, to: final)
        } catch let error as SnapshotError {
            try? fileManager.removeItem(at: partial)
            throw error
        } catch {
            try? fileManager.removeItem(at: partial)
            throw SnapshotError.writeFailed(error.localizedDescription)
        }
        var history = [manifest] + existing
        for old in history.dropFirst(limit) {
            try? fileManager.removeItem(at: ownerFolder.appendingPathComponent(old.id.uuidString))
        }
        history = Array(history.prefix(limit))
        return history
    }

    /// An owner's finished snapshots, newest first.
    public func history(owner: String) -> [SnapshotManifest] {
        let ownerFolder = folder(owner)
        guard let entries = try? fileManager.contentsOfDirectory(at: ownerFolder, includingPropertiesForKeys: nil) else {
            return []
        }
        return entries.compactMap { entry -> SnapshotManifest? in
            guard !entry.lastPathComponent.hasPrefix("."),
                  let data = try? Data(contentsOf: entry.appendingPathComponent("manifest.json")),
                  let manifest = try? JSONDecoder.library.decode(SnapshotManifest.self, from: data),
                  manifest.owner == owner, manifest.id.uuidString == entry.lastPathComponent else { return nil }
            return manifest
        }
        .sorted { $0.sequence > $1.sequence }
    }

    /// Reads and checks a snapshot's state, without touching any machine.
    public func load(_ manifest: SnapshotManifest) throws -> SaveStateFile {
        guard manifest.format <= SnapshotManifest.currentFormat else {
            throw SnapshotError.incompatible("it was saved by a newer version of MacElk.")
        }
        guard manifest.coreVersion == Electron.Snapshot.currentVersion else {
            throw SnapshotError.incompatible("it was saved by a different version of MacElk’s emulator.")
        }
        let url = folder(manifest.owner).appendingPathComponent(manifest.id.uuidString)
            .appendingPathComponent(manifest.stateFile)
        guard let data = try? Data(contentsOf: url) else { throw SnapshotError.notFound }
        guard data.count == manifest.stateByteCount, ElkLibrary.sha256(data) == manifest.stateSHA256 else {
            throw SnapshotError.damaged
        }
        let file: SaveStateFile
        do {
            file = try SaveStateFile(data: data)
        } catch {
            throw SnapshotError.damaged
        }
        guard file.snapshot.version == Electron.Snapshot.currentVersion else {
            throw SnapshotError.incompatible("it was saved by a different version of MacElk’s emulator.")
        }
        return file
    }

    public func thumbnailURL(_ manifest: SnapshotManifest) -> URL? {
        manifest.thumbnailFile.map {
            folder(manifest.owner).appendingPathComponent(manifest.id.uuidString).appendingPathComponent($0)
        }
    }

    public func delete(_ manifest: SnapshotManifest) throws {
        try fileManager.removeItem(at: folder(manifest.owner).appendingPathComponent(manifest.id.uuidString))
    }

    public func deleteAll(owner: String) throws {
        let ownerFolder = folder(owner)
        if fileManager.fileExists(atPath: ownerFolder.path) {
            try fileManager.removeItem(at: ownerFolder)
        }
    }

    /// Clears out saves that were interrupted. Finished snapshots are left
    /// alone.
    public func recover() {
        guard let owners = try? fileManager.contentsOfDirectory(at: root, includingPropertiesForKeys: nil) else { return }
        for owner in owners {
            guard let entries = try? fileManager.contentsOfDirectory(at: owner, includingPropertiesForKeys: nil) else { continue }
            for entry in entries where entry.lastPathComponent.hasPrefix(".partial-") {
                try? fileManager.removeItem(at: entry)
            }
        }
    }
}

extension ElkLibrary {
    /// The SHA-256 of `data`, as lowercase hex.
    public static func sha256(_ data: Data) -> String {
        // CryptoKit's, or ElkCore's where there's no CryptoKit.
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }
}

extension JSONEncoder {
    static var library: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        return encoder
    }
}

extension JSONDecoder {
    static var library: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }
}
