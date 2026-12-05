import ElkCore
import ElkHost
import Foundation

/// Discs, tapes and loading programs.
extension AgentTools {
    /// A machine younger than this (1.5 seconds) may still be starting: a
    /// BREAK then would leave the OS half set up, as on a real Electron.
    static let startingCycles: UInt64 = 3_000_000

    /// What's in each drive.
    static func driveLines(_ m: Electron) -> [String] {
        guard !m.drives.isEmpty else { return ["discs: no disc drives (load_disc fits a Plus 3)"] }
        return m.drives.indices.map { index in
            guard let disc = m.drives[index].disc else { return "drive \(index): empty" }
            guard let volume = try? DiscVolume(disc: disc) else { return "drive \(index): a disc (not one MacElk can catalogue)" }
            return "drive \(index): \(volume.isADFS ? "ADFS" : "DFS") disc \"\(volume.title())\""
        }
    }

    /// A disc's catalogue: each side's title, boot option and files.
    static func catalogueText(_ disc: Disc) -> String {
        guard let volume = try? DiscVolume(disc: disc) else { return "(a disc MacElk can't catalogue)" }
        return (0..<volume.sideCount).map { side in
            let options = ["off", "*LOAD", "*RUN", "*EXEC"]
            let items = (try? volume.items(at: DiscVolume.Location(side: side))) ?? []
            let files = items.map { item in
                if item.isDirectory {
                    return "  \(item.fullName.padding(toLength: 10, withPad: " ", startingAt: 0)) (directory)"
                }
                return "  \(item.fullName.padding(toLength: 10, withPad: " ", startingAt: 0)) load &\(String(item.loadAddress & 0xFFFF, radix: 16, uppercase: true)) exec &\(String(item.executionAddress & 0xFFFF, radix: 16, uppercase: true)) \(item.length) bytes"
            }
            let kind = volume.isADFS ? "ADFS" : "DFS side \(side)"
            return "\(kind): \"\(volume.title(side: side))\", boot \(options[volume.bootOption(side: side) & 3])\n" + files.joined(separator: "\n")
        }.joined(separator: "\n")
    }

    static func readFile(_ path: String) throws -> (url: URL, bytes: [UInt8]) {
        let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
        do {
            return (url, [UInt8](try Data(contentsOf: url)))
        } catch {
            throw ToolFailure("can't read \(url.path): \(error.localizedDescription)")
        }
    }

    static let mediaTools: [Tool] = [
        Tool(definition: ToolDefinition(
            name: "load_disc",
            description: "Put a disc image in a Plus 3 drive: ADFS .adf/.adl, or DFS .ssd/.dsd (read with ACP's 1770 DFS). With a disc interface cartridge (and no Plus 3) the disc goes in its drive and SHIFT-BREAK boots it; otherwise a Plus 3 is fitted if there isn't one, or ACP's DFS added for a DFS disc (a power cycle, as the app does). With boot=true (default, drive 0 only), boots it as the app does: SHIFT-BREAK for ADFS; for DFS, BREAK then *DISC and the disc's boot option. Then runs until it waits for input. Returns the disc's catalogue.",
            inputSchema: schema(["path": prop("string", "Path to the disc image"),
                                 "drive": prop("integer", "0 or 1 (default 0)"),
                                 "boot": prop("boolean", "Boot it (default true for drive 0)"),
                                 "max_seconds": prop("number", "Longest to wait after booting (default 30)")],
                                required: ["path"])
        )) { context, args in
            guard let path = args["path"]?.stringValue else { throw ToolFailure("path is required") }
            let (url, bytes) = try readFile(path)
            guard let format = Disc.ImageFormat(path: url.path), format != .img, format != .dos else {
                throw ToolFailure("\(url.lastPathComponent) isn't an Electron disc: the Plus 3 reads ADFS discs (.adf, .adl) and, with ACP's DFS, DFS discs (.ssd, .dsd)")
            }
            let drive = args["drive"]?.intValue ?? 0
            guard drive == 0 || drive == 1 else { throw ToolFailure("drive must be 0 or 1") }
            let boot = args["boot"]?.boolValue ?? (drive == 0)
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 30
            let isDFS = format == .ssd || format == .dsd
            let catalogue = catalogueText(try Disc.fromImage(bytes, format: format))
            return .text(try context.perform { session in
                var notes = [catalogue]
                var configuration = session.machine.configuration
                // A disc interface cartridge's drives take the disc as it is.
                let discInterface = configuration.plus3 == nil && session.machine.diskController != nil
                if !discInterface && (configuration.plus3 == nil || (isDFS && configuration.plus3 == .adfs)) {
                    configuration.plus3 = isDFS ? .adfsAndDFS : .adfs
                    session.powerCycle(configuration: configuration)
                    notes.insert(isDFS ? "(fitted a Plus 3, with ACP's 1770 DFS)" : "(fitted a Plus 3)", at: 0)
                }
                let m = session.machine
                guard drive < m.drives.count else { throw ToolFailure("there's no drive \(drive)") }
                m.insertDisc(try Disc.fromImage(bytes, format: format), drive: drive)
                guard boot && drive == 0 else { return notes.joined(separator: "\n") }
                if isDFS && !discInterface {
                    // ADFS has the higher priority, so BREAK, then into the
                    // DFS and the disc's boot option (in sector 1).
                    let option = bytes.count > 0x106 ? Int(bytes[0x106] >> 4 & 3) : 0
                    if m.cycles > startingCycles {
                        m.pressBreak()
                        session.advance(seconds: 0.5)
                    }
                    runUntilIdle(session, maxSeconds: 5)
                    m.paste("*DISC\n" + ["", "*LOAD !BOOT\n", "*RUN !BOOT\n", "*EXEC !BOOT\n"][option])
                } else {
                    if m.cycles <= startingCycles {
                        runUntilIdle(session, maxSeconds: 5)
                    }
                    m.shiftBreak()
                    session.advance(seconds: 0.5)
                }
                let idle = runUntilIdle(session, maxSeconds: maxSeconds)
                if !idle { notes.append("(still running after \(maxSeconds)s)") }
                return summary(session, extra: notes.joined(separator: "\n"))
            })
        },

        Tool(definition: ToolDefinition(
            name: "eject_disc",
            description: "Take the disc out of a drive.",
            inputSchema: schema(["drive": prop("integer", "0 or 1 (default 0)")])
        )) { context, args in
            let drive = args["drive"]?.intValue ?? 0
            guard drive == 0 || drive == 1 else { throw ToolFailure("drive must be 0 or 1") }
            return .text(try context.perform { session in
                guard drive < session.machine.drives.count else { throw ToolFailure("there's no drive \(drive)") }
                session.machine.insertDisc(nil, drive: drive)
                return "drive \(drive) empty"
            })
        },

        Tool(definition: ToolDefinition(
            name: "load_tape",
            description: "Put a .uef or .csw tape image in the cassette recorder. With load=true (default), types CHAIN \"\" (after *TAPE if a Plus 3 is fitted) and runs until it's loaded: the motor off for 20 seconds, nothing read for 10 with it on (a loader waiting for a key), or the tape's end. Tapes load at real speed (1200 baud: a few KB takes about a minute of emulated time, which runs much faster). Use command for tapes that load another way, e.g. \"*RUN\".",
            inputSchema: schema(["path": prop("string", "Path to the .uef or .csw file"),
                                 "load": prop("boolean", "Load the first program (default true)"),
                                 "command": prop("string", "Command to load with (default CHAIN \"\")"),
                                 "max_seconds": prop("number", "Longest to wait (default 300)")],
                                required: ["path"])
        )) { context, args in
            guard let path = args["path"]?.stringValue else { throw ToolFailure("path is required") }
            let (url, bytes) = try readFile(path)
            let isCSW = url.pathExtension.lowercased() == "csw"
            @Sendable func makeTape() throws -> Tape { isCSW ? try CSW.tape(bytes) : try UEF.tape(bytes) }
            let length = String(format: "%.0f", try makeTape().duration)
            let load = args["load"]?.boolValue ?? true
            let command = args["command"]?.stringValue ?? "CHAIN \"\""
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 300
            return .text(try context.perform { session in
                let m = session.machine
                m.insertTape(try makeTape())
                let loaded = "tape: \(url.lastPathComponent) (\(length)s long)"
                guard load else { return loaded }
                m.paste((m.diskController != nil ? "*TAPE\n" : "") + command + "\n")
                // Until it's loaded: a program that's taken over reads the
                // keyboard itself, so it never looks idle to the OS.
                let result = m.runUntilTapeLoaded(maxSeconds: maxSeconds) { session.advance(seconds: $0) }
                let note = !result.started ? "\n(the tape didn't start: try another command)"
                    : result.finished ? "" : "\n(still loading after \(maxSeconds)s)"
                return summary(session, extra: loaded + note)
            })
        },

        Tool(definition: ToolDefinition(
            name: "rewind_tape",
            description: "Rewind the tape to the start.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                guard session.machine.tape != nil else { return "no tape" }
                session.machine.rewindTape()
                return "rewound"
            })
        },

        Tool(definition: ToolDefinition(
            name: "eject_tape",
            description: "Take the tape out of the cassette recorder.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                guard session.machine.tape != nil else { return "no tape" }
                session.machine.insertTape(nil)
                return "tape ejected"
            })
        },

        Tool(definition: ToolDefinition(
            name: "load_program",
            description: "Load a file from a disc image (DFS .ssd/.dsd, or ADFS .adf/.adl from the root directory) straight into memory, without a disc system: BASIC at PAGE (then run_command RUN), machine code at its load address (then CALL it).",
            inputSchema: schema(["path": prop("string", "Path to the disc image"),
                                 "file": prop("string", "File name on the disc, e.g. GAME or $.GAME")],
                                required: ["path", "file"])
        )) { context, args in
            guard let path = args["path"]?.stringValue, let name = args["file"]?.stringValue else {
                throw ToolFailure("path and file are required")
            }
            let (url, bytes) = try readFile(path)
            guard let format = Disc.ImageFormat(path: url.path) else { throw ToolFailure("\(url.lastPathComponent) isn't a disc image") }
            let volume = try DiscVolume(disc: try Disc.fromImage(bytes, format: format))
            let location = DiscVolume.Location()
            let items = try volume.items(at: location).filter { !$0.isDirectory }
            let wanted = name.uppercased()
            guard let item = items.first(where: { $0.fullName.uppercased() == wanted || $0.name.uppercased() == wanted }) else {
                throw ToolFailure("no file \(name) on the disc (it has \(items.map(\.fullName).joined(separator: ", ")))")
            }
            let contents = volume.contents(of: item, at: location)
            let isBASIC = contents.first == 0x0D
            return .text(try context.perform { session in
                if isBASIC {
                    session.machine.loadBASIC(contents)
                } else {
                    session.machine.load(contents, at: UInt16(truncatingIfNeeded: item.loadAddress))
                }
                return "loaded \(item.fullName)\(isBASIC ? " (BASIC, at PAGE)" : ""): \(contents.count) bytes, load &\(String(item.loadAddress & 0xFFFF, radix: 16, uppercase: true)), exec &\(String(item.executionAddress & 0xFFFF, radix: 16, uppercase: true))"
            })
        },
    ]
}
