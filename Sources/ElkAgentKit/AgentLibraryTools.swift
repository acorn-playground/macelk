import ElkCore
import ElkHost
import ElkLibrary
import Foundation

/// The Game Library's top 20, bundled with MacElk: list them, and play one
/// on the machine it needs.
extension AgentTools {
    static let libraryTools: [Tool] = [
        Tool(definition: ToolDefinition(
            name: "list_games",
            description: "The Electron Top 20 bundled with MacElk (voted for by the retro community, from The Lairds Lair): each game's id, rank, title, publisher, year, what it needs and how it loads. play_game plays one.",
            inputSchema: schema()
        )) { _, _ in
            let catalogue = Catalogue.top20
            let lines = catalogue.games.map { game in
                var line = "\(game.id): #\(game.rank) \(game.title)"
                let credits = [game.publisher, game.year.map(String.init)].compactMap { $0 }
                if !credits.isEmpty { line += " (\(credits.joined(separator: ", ")))" }
                line += " — \(game.machine.summary); loads with \(game.loadCommand)"
                if ElkLibrary.tapeURL(for: game) == nil { line += " [tape not included]" }
                return line
            }
            return .text(catalogue.title + "\n" + lines.joined(separator: "\n"))
        },

        Tool(definition: ToolDefinition(
            name: "play_game",
            description: "Play a game from the bundled top 20 (list_games has their ids): fits the hardware it needs (a power cycle, if that changes anything), puts its tape in, loads it with its command and runs until it waits for input. Returns the screen and the game's tip (some wait for SPACE before loading more: press_keys then).",
            inputSchema: schema(["id": prop("string", "The game's id, e.g. elite, repton-3, chuckie-egg"),
                                 "max_seconds": prop("number", "Longest to wait (default 300)")],
                                required: ["id"])
        )) { context, args in
            guard let id = args["id"]?.stringValue else { throw ToolFailure("id is required") }
            guard let game = Catalogue.top20.game(id: id.lowercased()) else {
                throw ToolFailure("there's no game \"\(id)\": list_games has their ids")
            }
            guard let url = ElkLibrary.tapeURL(for: game), let data = FileManager.default.contents(atPath: url.path) else {
                throw ToolFailure("\(game.title)'s tape isn't included in this copy of MacElk")
            }
            let bytes = [UInt8](data)
            _ = try UEF.tape(bytes)
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 300
            return .text(try context.perform { session in
                var notes = ["\(game.title) (#\(game.rank) in the Electron Top 20)"]
                var configuration = session.machine.configuration
                let need = game.machine
                if configuration.memory != need.memory || (need.plus1 && !configuration.plus1)
                    || (need.plus3 != nil && configuration.plus3 != need.plus3) {
                    configuration.memory = need.memory
                    if need.plus1 { configuration.plus1 = true }
                    if let plus3 = need.plus3 { configuration.plus3 = plus3 }
                    session.powerCycle(configuration: configuration)
                    notes.append("(fitted what it needs: \(need.summary))")
                }
                let m = session.machine
                if m.cycles <= startingCycles {
                    _ = runUntilIdle(session, maxSeconds: 5)
                }
                m.insertTape(try UEF.tape(bytes))
                m.paste((m.diskController != nil ? "*TAPE\n" : "") + game.loadCommand + "\n")
                // Until the tape's done (a game that's loaded reads the
                // keyboard itself, so it never looks idle to the OS).
                let result = m.runUntilTapeLoaded(maxSeconds: maxSeconds) { session.advance(seconds: $0) }
                if !result.started {
                    notes.append("(the tape didn't start)")
                } else if !result.finished {
                    notes.append("(still loading after \(maxSeconds)s)")
                }
                if let tip = game.tip { notes.append("Tip: \(tip)") }
                return summary(session, extra: notes.joined(separator: "\n"))
            })
        },
    ]
}
