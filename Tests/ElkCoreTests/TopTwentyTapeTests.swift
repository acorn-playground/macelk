import ElkCapture
import ElkCore
import ElkLibrary
import Foundation
import Testing

/// The Game Library's catalogue and bundled media.
@Suite struct GameLibraryTests {
    @Test func catalogueIsComplete() {
        let catalogue = Catalogue.top20
        #expect(catalogue.games.map(\.rank) == Array(1...20))
        #expect(Set(catalogue.games.map(\.id)).count == 20)
        for game in catalogue.games {
            #expect(ElkLibrary.coverURL(for: game) != nil, "\(game.title) has no cover")
            #expect(ElkLibrary.tapeURL(for: game) != nil, "\(game.title)'s tape isn't bundled")
        }
    }

    @Test func myGamesKeepsGames() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("MyGames-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let snapper = try #require(Catalogue.top20.game(id: "snapper"))
        let tape = try #require(ElkLibrary.tapeURL(for: snapper))
        let media = try MyGames.readMedia(at: tape)
        #expect(media.kind == .tape)
        let store = MyGames(root: root)
        let added = try await store.add(PersonalGame(title: "Snapper", plus1: true, start: .type("CHAIN \"SNAPPER\"")),
                                        media: media, cover: nil)
        #expect(added.mediaFile == "tape.uef")
        // A new store reads what was saved.
        let reopened = MyGames(root: root)
        let game = try #require(await reopened.games.first)
        #expect(game.id == added.id && game.title == added.title && game.start == added.start && game.plus1)
        #expect(reopened.mediaURL(game).map { FileManager.default.fileExists(atPath: $0.path) } == true)
        try await reopened.remove(id: game.id)
        #expect(await reopened.games.isEmpty)
    }
}

/// Every bundled tape on the shelf loads and runs on a plain Electron, as
/// the Game Library plays it: CHAIN "" (or the catalogue's command), then
/// running until the cassette motor stops for good. Each game's screen is
/// saved as a PNG in MACELK_GAME_SCREENSHOTS, if it's set, to look at.
///
/// Slow (up to 15 minutes of emulated loading for each of 20 games), so
/// only with
/// MACELK_GAME_TESTS=1, in a release build:
///
///     MACELK_GAME_TESTS=1 swift test -c release --filter TopTwentyTapeTests
@Suite(.enabled(if: ProcessInfo.processInfo.environment["MACELK_GAME_TESTS"] == "1"))
struct TopTwentyTapeTests {
    static let games = Catalogue.top20.games.filter { ElkLibrary.tapeURL(for: $0) != nil }
    /// Keys to press once loading stops (each followed by waiting for any
    /// more loading): for loaders that show a title and wait before
    /// loading the game itself, and questions before the game starts.
    static let continueKeys = [
        // The title, then a blank screen once the game's loaded.
        "palace-of-magic": [" ", " "],
        // The title, the keys, male or female, and yes.
        "citadel": [" ", "1", "M", "Y"],
        "repton-3": ["1"],
        "repton": [" "],
    ]

    @Test(arguments: games)
    func loadsAndRuns(_ game: CuratedGame) throws {
        let url = try #require(ElkLibrary.tapeURL(for: game))
        let machine = bootedElectron()
        let tv = TVOutput()
        machine.tv = tv
        machine.insertTape(try UEF.tape([UInt8](Data(contentsOf: url))))
        machine.type(game.loadCommand + "\n")

        // Until the motor's been off for 20 seconds after it last ran.
        var second = 0
        var motorLastOn: Int?
        func runUntilLoaded() {
            let start = second
            while second < 900 {
                machine.run(seconds: 1)
                second += 1
                if machine.ula.motorOn { motorLastOn = second }
                if let last = motorLastOn, last > start || start == 0, second - last >= 20 { break }
                if second - start >= 60 && (motorLastOn ?? 0) <= start { break }
            }
        }
        runUntilLoaded()
        for key in Self.continueKeys[game.id] ?? [] {
            machine.type(key)
            runUntilLoaded()
        }
        let screen = machine.screenText().joined(separator: "\n")
        if let folder = ProcessInfo.processInfo.environment["MACELK_GAME_SCREENSHOTS"] {
            let directory = URL(fileURLWithPath: folder)
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try Screenshot.writePNG(tv, to: directory.appendingPathComponent("\(game.id).png"))
            try? (screen + "\n").write(to: directory.appendingPathComponent("\(game.id).txt"), atomically: true, encoding: .utf8)
        }

        // Where the CPU spends 0.2 seconds, by region.
        var inBASIC = 0
        var samples = 0
        for _ in 0..<4000 {
            machine.run(cycles: 100)
            samples += 1
            if (0x8000..<0xC000).contains(Int(machine.cpu.pc)) { inBASIC += 1 }
        }

        #expect(motorLastOn != nil, "\(game.title): the motor never started")
        #expect(!machine.ula.motorOn, "\(game.title): still loading after \(second) seconds")
        #expect(inBASIC < samples / 2, "\(game.title): in BASIC (\(inBASIC) of \(samples))\n\(screen)")
        for message in ["Searching", "Loading", "Rewind tape", "Data?", "Block?", "Header?", "Bad program"] {
            #expect(!screen.contains(message), "\(game.title): \(message)\n\(screen)")
        }
        let lastLine = screen.split(separator: "\n").last { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? ""
        #expect(!lastLine.hasPrefix(">"), "\(game.title): at BASIC's prompt\n\(screen)")
    }
}
