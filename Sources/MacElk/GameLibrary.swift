import AppKit
import ElkCore
import ElkLibrary
import Foundation
import Observation

/// The Game Library's state, shared by every window: the Electron Top 20
/// (bundled, tapes and all), the user's own games, and the quick saves.
/// (After MacBeeb's ClassicsLibrary, without its downloads: MacElk's games
/// come with it.)
@MainActor @Observable
final class GameLibrary {
    static let shared = GameLibrary()

    let catalogue = Catalogue.top20
    @ObservationIgnored let snapshots = SnapshotStore(root: SnapshotStore.defaultRoot)
    @ObservationIgnored let myGames = MyGames(root: MyGames.defaultRoot)

    /// The user's own games, in the order they were added.
    private(set) var personalGames: [PersonalGame] = []
    /// Games waiting for the user to fill in their details, first first.
    var drafts: [GameDraft] = []
    /// Bumped when any game's quick saves change.
    private(set) var snapshotChanges = 0
    /// Each game's newest snapshot, by owner (a top 20 game's ID, or one of
    /// My Games' IDs).
    private(set) var latestSnapshots: [String: SnapshotManifest] = [:]
    /// A game for the bookshelf to select and show (DocumentationCapture).
    var requestedSelection: String?

    private init() {
        Task {
            await snapshots.recover()
            await refresh()
        }
    }

    /// Re-reads My Games and the snapshots.
    func refresh() async {
        try? await myGames.reconcile()
        personalGames = await myGames.games
        await loadLatestSnapshots()
    }

    private func loadLatestSnapshots() async {
        var latest: [String: SnapshotManifest] = [:]
        for owner in catalogue.games.map(\.id) + personalGames.map(\.id.uuidString) {
            if let newest = await snapshots.history(owner: owner).first {
                latest[owner] = newest
            }
        }
        latestSnapshots = latest
    }

    func noteSnapshotsChanged() {
        snapshotChanges += 1
        Task { await loadLatestSnapshots() }
    }

    func personalGame(id: UUID) -> PersonalGame? {
        personalGames.first { $0.id == id }
    }

    /// The setup a top 20 game is played on.
    static func setup(for game: CuratedGame) -> MachineSetup {
        var setup = MachineSetup()
        setup.memory = game.machine.memory
        setup.plus1 = game.machine.plus1
        setup.plus3 = game.machine.plus3
        return setup
    }

    /// The setup one of My Games is played on: what the user chose (and a
    /// Plus 3 for a disc, if they didn't choose one).
    static func setup(for game: PersonalGame) -> MachineSetup {
        var setup = MachineSetup()
        setup.memory = game.memory
        setup.plus1 = game.plus1
        setup.plus3 = game.plus3
        if game.mediaKind == .disc && setup.plus3 == nil, let file = game.mediaFile {
            let format = Disc.ImageFormat(path: file)
            setup.plus3 = format == .ssd || format == .dsd ? .adfsAndDFS : .adfs
        }
        return setup
    }

    // MARK: My Games

    /// Adds dropped or chosen files: each tape or disc (with its picture)
    /// becomes one of My Games, whose details the user fills in.
    func addFiles(_ urls: [URL]) {
        let groups = MyGames.group(urls)
        guard !groups.isEmpty else { return }
        Task {
            for group in groups {
                var media: MediaFile?
                if let url = group.media {
                    do {
                        media = try await Task.detached { try MyGames.readMedia(at: url) }.value
                    } catch {
                        Platform.showError(error)
                        continue
                    }
                }
                var cover = group.cover
                if let url = cover {
                    do {
                        _ = try await Task.detached { try MyGames.checkCover(at: url) }.value
                    } catch {
                        Platform.showError(error)
                        cover = nil
                        if media == nil { continue }
                    }
                }
                drafts.append(GameDraft(media: media, cover: cover))
            }
        }
    }

    /// Add Games…: tapes, discs and pictures.
    func chooseFiles() {
        Platform.chooseFiles(.tapesDiscsAndImages, multiple: true,
                             message: "Choose tapes, disc images and cover pictures. A tape or disc and a picture with the same name make one game.") { urls in
            guard !urls.isEmpty else { return }
            self.addFiles(urls)
        }
    }

    /// Edits a game's details.
    func edit(_ game: PersonalGame) {
        drafts.append(GameDraft(editing: game, mediaName: game.mediaFile.map { _ in game.title },
                                cover: myGames.coverURL(game)))
    }

    /// Saves a draft: a new game, or changes to one.
    func save(_ draft: GameDraft) async -> Bool {
        do {
            if draft.isNew {
                try await myGames.add(draft.game, media: draft.media, cover: draft.newCover)
            } else {
                try await myGames.update(draft.game)
                if let media = draft.media { try await myGames.setMedia(media, for: draft.game.id) }
                if let cover = draft.newCover { try await myGames.setCover(cover, for: draft.game.id) }
            }
        } catch {
            Platform.showError(error)
            return false
        }
        drafts.removeAll { $0.id == draft.id }
        await refresh()
        return true
    }

    func cancel(_ draft: GameDraft) {
        drafts.removeAll { $0.id == draft.id }
    }

    /// Adds the files dropped on one of My Games: a tape or disc gives it
    /// that, a picture its cover.
    func attach(_ urls: [URL], to game: PersonalGame) -> Bool {
        let media = urls.first(where: MyGames.isMediaName)
        let cover = urls.first(where: MyGames.isCoverName)
        guard media != nil || cover != nil else { return false }
        Task {
            do {
                if let media {
                    let file = try await Task.detached { try MyGames.readMedia(at: media) }.value
                    if game.mediaFile != nil && !confirmReplacingMedia(of: game) { return }
                    try await myGames.setMedia(file, for: game.id)
                }
                if let cover {
                    try await myGames.setCover(cover, for: game.id)
                }
            } catch {
                Platform.showError(error)
            }
            await refresh()
        }
        return true
    }

    func chooseMedia(for game: PersonalGame) {
        Platform.chooseFiles(.tapesAndDiscs, message: "Choose the tape or disc image for \(game.title).") { urls in
            guard let url = urls.first else { return }
            _ = self.attach([url], to: game)
        }
    }

    func chooseCover(for game: PersonalGame) {
        Platform.chooseFiles(.images, message: "Choose a cover picture for \(game.title).") { urls in
            guard let url = urls.first else { return }
            _ = self.attach([url], to: game)
        }
    }

    private func confirmReplacingMedia(of game: PersonalGame) -> Bool {
        Platform.confirm(title: "Replace \(game.title)’s tape or disc?",
                         message: "MacElk’s copy of the old one is deleted, with anything saved to it. Quick saves are kept, but may not suit the new one.",
                         action: "Replace")
    }

    /// Deletes one of My Games, after asking. Its quick saves stay.
    func remove(_ game: PersonalGame) {
        guard Platform.confirm(title: "Remove \(game.title) from My Games?",
                               message: "MacElk’s copies of its tape or disc and cover are deleted, with anything saved to a disc. The files you added it from aren’t touched, and its quick saves are kept.",
                               action: "Remove", destructive: true) else { return }
        Task {
            do {
                try await myGames.remove(id: game.id)
            } catch {
                Platform.showError(error)
            }
            await refresh()
        }
    }
}

/// One of My Games being added or edited: its details, and any tape, disc
/// or cover to copy in when it's saved.
struct GameDraft: Identifiable {
    var game: PersonalGame
    var isNew: Bool
    /// A tape or disc to copy in.
    var media: MediaFile?
    /// A picture to copy in.
    var newCover: URL?
    /// What the game has already (when editing).
    var existingMediaName: String?
    var existingCover: URL?

    var id: UUID { game.id }

    /// A new game, with its details guessed from its file.
    init(media: MediaFile?, cover: URL?) {
        var game = PersonalGame(title: media?.suggestedTitle
                                ?? cover.map { $0.deletingPathExtension().lastPathComponent } ?? "")
        game.plus3 = media?.suggestedPlus3
        self.game = game
        isNew = true
        self.media = media
        newCover = cover
    }

    init(editing game: PersonalGame, mediaName: String?, cover: URL?) {
        self.game = game
        isNew = false
        existingMediaName = mediaName
        existingCover = cover
    }

    var hasMedia: Bool { media != nil || existingMediaName != nil }
    /// A tape or a disc: the new file's, or the one it has.
    var mediaKind: MediaKind? { media?.kind ?? game.mediaKind }
    /// The cover to show: the new one, or the one it has.
    var shownCover: URL? { newCover ?? existingCover }
}

// MARK: Playing

/// Starts library games and restores snapshots in the machine in front (or
/// a new one), asking before taking over a machine that's busy. (As
/// MacBeeb's.)
@MainActor
enum Player {
    static func play(_ game: CuratedGame, openMachine: @escaping () -> Void) {
        guard let url = ElkLibrary.tapeURL(for: game) else { return }
        let owner = GameOwner(id: game.id, gameID: game.id, title: game.title, kind: .tape)
        let start: StartMethod = game.command.map { .type($0) } ?? .load
        run(owner, openMachine: openMachine) {
            $0.play(owner, setup: GameLibrary.setup(for: game), media: url, start: start)
        }
    }

    static func play(_ game: PersonalGame, openMachine: @escaping () -> Void) {
        guard let url = GameLibrary.shared.myGames.mediaURL(game), let kind = game.mediaKind else { return }
        let owner = GameOwner(id: game.id.uuidString, gameID: nil, title: game.title, kind: kind)
        run(owner, openMachine: openMachine) {
            $0.play(owner, setup: GameLibrary.setup(for: game), media: url, start: game.start)
        }
    }

    private static func run(_ owner: GameOwner, openMachine: () -> Void, launch: @escaping (MachineController) -> Void) {
        guard let machine = MachineController.frontmost else {
            MachineController.pendingLaunch = launch
            openMachine()
            return
        }
        if machine.isPlayingSomething && machine.snapshotOwner?.id != owner.id {
            guard Platform.confirm(title: "Play \(owner.title)?",
                                   message: "The Electron restarts with \(owner.title), replacing “\(machine.title)”. Anything unsaved there is lost (Quick Save, ⇧⌘F6, keeps a game as it is).",
                                   action: "Play") else { return }
        }
        launch(machine)
    }

    static func restore(_ snapshot: SnapshotManifest, title: String, openMachine: @escaping () -> Void) {
        guard let machine = MachineController.frontmost else {
            MachineController.pendingLaunch = { $0.quickLoad(snapshot) }
            openMachine()
            return
        }
        if machine.isPlayingSomething && machine.snapshotOwner?.id != snapshot.owner {
            guard Platform.confirm(title: "Restore \(title)?",
                                   message: "The Electron is replaced by the snapshot, and “\(machine.title)” is taken out. Anything unsaved there is lost.",
                                   action: "Restore") else { return }
        }
        machine.quickLoad(snapshot)
        NotificationCenter.default.post(name: EmulatorNSView.bringToFront, object: machine.host)
    }
}

/// The game whose tape or disc is in a machine, which owns its quick saves.
struct GameOwner: Equatable, Sendable {
    /// A top 20 game's ID, or one of My Games' IDs.
    var id: String
    /// The top 20 game, if it's one.
    var gameID: String?
    var title: String
    var kind: MediaKind
}
