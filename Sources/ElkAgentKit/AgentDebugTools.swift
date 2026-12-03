import ElkCore
import ElkHost
import Foundation

/// Debugging tools, on MacElk's debugger: memory, breakpoints, stepping,
/// registers, tracing and the hardware's state.
extension AgentTools {
    /// An address argument: a number or an expression (registers, memory,
    /// the OS's entry points), e.g. "&1900", "PC+3", "{&FFFE}", "OSWRCH".
    static func address(_ args: JSONValue, _ key: String, in machine: Electron) throws -> Int? {
        guard let value = args[key] else { return nil }
        if let n = value.intValue {
            return n
        }
        guard let text = value.stringValue else { throw ToolFailure("\(key) must be a number or expression") }
        do {
            return try machine.debugger.evaluate(text)
        } catch {
            throw ToolFailure("\(key): \(error)")
        }
    }

    static func flags(_ p: UInt8) -> String {
        zip("NV-BDIZC", (0..<8).reversed()).map { ch, bit in p & 1 << bit != 0 ? ch : Character(ch.lowercased()) }
            .map(String.init).joined()
    }

    static func registerLine(_ m: Electron) -> String {
        let cpu = m.cpu
        return "PC=&\(hex(m.instructionAddress, 4)) A=&\(hex(cpu.a)) X=&\(hex(cpu.x)) Y=&\(hex(cpu.y)) S=&\(hex(cpu.s)) P=\(flags(cpu.p))"
            + (m.isAtInstruction ? "" : " (mid-instruction)")
    }

    /// Disassembly from `start`, marking `pc`, breakpoints and calls to the
    /// OS's entry points.
    static func disassembly(_ m: Electron, from start: UInt16, count: Int, mark pc: UInt16?) -> String {
        let disassembler = M6502Disassembler(variant: .nmos)
        let read = { (a: UInt16) in m.peek(a) }
        let breakpoints = m.debuggerIfCreated?.breakpoints ?? []
        var address = start
        var lines: [String] = []
        for _ in 0..<count {
            let (text, length) = disassembler.disassemble(at: address, read: read)
            let bytes = (0..<length).map { read(address &+ UInt16($0)) }
            let marker = address == pc ? "> " : "  "
            var line = "\(marker)\(hex(address, 4))  \(bytes.map(hex).joined(separator: " ").padding(toLength: 9, withPad: " ", startingAt: 0))  \(text)"
            var notes: [String] = []
            if bytes.count == 3, [0x20, 0x4C].contains(bytes[0]),
               let name = Debugger.osEntryName(UInt16(bytes[2]) << 8 | UInt16(bytes[1])) {
                notes.append(name)
            }
            let here = breakpoints.filter { $0.kind.contains(.execute) && $0.covers(address) }
            if !here.isEmpty {
                notes.append("breakpoint " + here.map { "\($0.id)" }.joined(separator: ","))
            }
            if !notes.isEmpty {
                line += String(repeating: " ", count: max(1, 34 - line.count)) + "; " + notes.joined(separator: ", ")
            }
            lines.append(line)
            address &+= UInt16(length)
        }
        return lines.joined(separator: "\n")
    }

    /// Where the debugger stopped, the registers and the code there.
    static func debugSummary(_ session: MachineSession, reason: StopReason?) -> String {
        let m = session.machine
        var text = reason.map { "stopped: \($0)" } ?? "still running (time limit reached)"
        text += "\n" + registerLine(m)
        let pc = m.instructionAddress
        text += "\n" + disassembly(m, from: pc, count: 6, mark: pc)
        return text + "\n[t=\(seconds(m.cycles, 6))s, cycle \(m.cycles)]"
    }

    /// Runs a debugger command to its end through the session (so the
    /// picture and any recording keep up), for at most `maxSeconds`.
    /// Returns why it stopped, or nil if the time ran out.
    static func debugRun(_ session: MachineSession, _ command: RunCommand, maxSeconds: Double) -> StopReason? {
        let m = session.machine
        let debugger = m.debugger
        debugger.begin(command)
        let deadline = m.cycles + UInt64(max(0, maxSeconds) * 2_000_000)
        while debugger.stopReason == nil && m.cycles < deadline {
            session.advance(cycles: Int(min(20_000, deadline - m.cycles)))
        }
        if debugger.stopReason == nil {
            // Out of time: drop the command.
            debugger.begin(.continue)
        }
        return debugger.stopReason
    }

    static func describe(_ b: Breakpoint) -> String {
        let kind = b.kind == .execute ? "execute" : b.kind == .read ? "read" : b.kind == .write ? "write" : "access"
        var text = "\(kind) &\(hex(b.start, 4))" + (b.end != b.start ? "-&\(hex(b.end, 4))" : "")
        if let page = b.romPage { text += " in ROM page \(page)" }
        if let condition = b.condition { text += " if \(condition)" }
        if let target = b.hitTarget { text += " from hit \(target)" }
        if !b.enabled { text += " (disabled)" }
        return text + ", hit \(b.hitCount) times"
    }

    static let debugTools: [Tool] = [
        Tool(definition: ToolDefinition(
            name: "peek",
            description: "Read memory as the CPU sees it, without side effects (I/O registers are peeked, not read; &8000-&BFFF is the paged ROM selected). space screen reads the RAM the ULA shows instead (different from the CPU's view with the Master RAM Board's shadow RAM). Returns a hex dump, or with path, writes the bytes to a file instead (raw binary, up to 64K). Addresses can be numbers or expressions (e.g. \"PC\", \"{&FFFE}\").",
            inputSchema: schema(["address": prop("string", "Start address: &1900, $1900, 0x1900, decimal or an expression"),
                                 "length": prop("integer", "Bytes (default 64; max 4096, or 65536 with path)"),
                                 "path": prop("string", "Write the bytes to this file instead of returning them"),
                                 "space": ["type": "string", "enum": ["cpu", "screen"], "description": "cpu (default) or screen"] as JSONValue],
                                required: ["address"])
        )) { context, args in
            let screen: Bool
            switch args["space"]?.stringValue ?? "cpu" {
            case "cpu": screen = false
            case "screen": screen = true
            default: throw ToolFailure("space must be cpu or screen")
            }
            let path = args["path"]?.stringValue.map { ($0 as NSString).expandingTildeInPath }
            let length = min(max(args["length"]?.intValue ?? 64, 1), path == nil ? 4096 : 65536)
            return .text(try context.perform { session in
                let m = session.machine
                guard let address = try address(args, "address", in: m), (0...0xFFFF).contains(address) else {
                    throw ToolFailure("address must be 0-&FFFF")
                }
                let count = min(length, 0x10000 - address)
                let bytes = (0..<count).map { offset in
                    let a = UInt16(address + offset)
                    return screen ? m.peekScreen(a) : m.peek(a)
                }
                guard let path else { return hexDump(bytes, address: address) }
                let url = URL(fileURLWithPath: path)
                do {
                    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                    try Data(bytes).write(to: url)
                } catch {
                    throw ToolFailure("can't write \(path): \(error.localizedDescription)")
                }
                return "wrote \(bytes.count) bytes from &\(hex(UInt16(address), 4)) to \(path)"
            })
        },

        Tool(definition: ToolDefinition(
            name: "poke",
            description: "Write bytes to RAM (&0000-&7FFF, as the CPU sees it: with a memory upgrade, its fast RAM where the CPU would use it). ROM and I/O can't be written.",
            inputSchema: schema(["address": prop("string", "Start address or expression"),
                                 "bytes": ["type": "array", "items": ["type": "integer"], "description": "Values 0-255"]],
                                required: ["address", "bytes"])
        )) { context, args in
            guard let bytes = args["bytes"]?.arrayValue?.compactMap(\.intValue), !bytes.isEmpty,
                  bytes.allSatisfy({ (0...255).contains($0) }) else {
                throw ToolFailure("bytes must be an array of 0-255")
            }
            return .text(try context.perform { session in
                let m = session.machine
                guard let address = try address(args, "address", in: m) else { throw ToolFailure("address is required") }
                guard address >= 0 && address + bytes.count <= 0x8000 else {
                    throw ToolFailure("only RAM (&0000-&7FFF) can be written")
                }
                for (offset, byte) in bytes.enumerated() {
                    m.poke(UInt16(address + offset), UInt8(byte))
                }
                return "wrote \(bytes.count) bytes at &\(hex(UInt16(address), 4))"
            })
        },

        Tool(definition: ToolDefinition(
            name: "disassemble",
            description: "Disassemble 6502 code as the CPU sees memory now. Default: from the current instruction. Marks the PC, breakpoints and calls to OS entry points.",
            inputSchema: schema(["address": prop("string", "Start address or expression (default PC)"),
                                 "count": prop("integer", "Instructions (default 16, max 256)")])
        )) { context, args in
            let count = min(max(args["count"]?.intValue ?? 16, 1), 256)
            return .text(try context.perform { session in
                let m = session.machine
                let pc = m.instructionAddress
                let start = try address(args, "address", in: m).map { UInt16(truncatingIfNeeded: $0) } ?? pc
                return disassembly(m, from: start, count: count, mark: pc)
            })
        },

        Tool(definition: ToolDefinition(
            name: "registers",
            description: "The CPU's registers, flags (upper case = set), the paged ROM selected, the top of the stack, and whether the debugger has stopped the machine.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                let m = session.machine
                var lines = [registerLine(m)]
                lines.append("ROM page \(m.ula.romPage) (\(m.romPageName(m.ula.romPage)))")
                let stack = m.stackContents.prefix(8)
                if !stack.isEmpty {
                    lines.append("stack: " + stack.map { "&\(hex($0.address, 4))=&\(hex($0.value))" }.joined(separator: " "))
                }
                lines.append("cycle \(m.cycles)")
                if let reason = m.debuggerIfCreated?.stopReason {
                    lines.append("stopped: \(reason)")
                }
                return lines.joined(separator: "\n")
            })
        },

        Tool(definition: ToolDefinition(
            name: "set_register",
            description: "Set a register (A X Y S P PC) or flag (C Z I D V N). PC can only be set between instructions, e.g. at a breakpoint or after a step.",
            inputSchema: schema(["name": prop("string", "Register or flag"),
                                 "value": prop("string", "Value or expression")],
                                required: ["name", "value"])
        )) { context, args in
            guard let name = args["name"]?.stringValue else { throw ToolFailure("name is required") }
            return .text(try context.perform { session in
                let m = session.machine
                guard let value = try address(args, "value", in: m) else { throw ToolFailure("value is required") }
                do {
                    try m.setRegister(name, to: value)
                } catch {
                    throw ToolFailure("\(error)")
                }
                return registerLine(m)
            })
        },

        Tool(definition: ToolDefinition(
            name: "set_breakpoint",
            description: "Stop when the CPU executes an address (default), or reads or writes it (a watchpoint). Then use continue (or any tool that runs the machine: it reports the stop). Ranges, conditions (e.g. \"A == &41 && {&70} > 3\"; CYCLES is the 2MHz cycle count) and hit counts are supported. Returns the breakpoint's ID.",
            inputSchema: schema(["address": prop("string", "Address or expression (e.g. &1900, OSWRCH)"),
                                 "end": prop("string", "Last address of a range (default: just address)"),
                                 "type": ["type": "string", "enum": ["execute", "read", "write", "access"],
                                          "description": "What to stop on (default execute; access is read or write)"] as JSONValue,
                                 "condition": prop("string", "Only when this is true"),
                                 "hit_count": prop("integer", "Only stop on this hit (and later ones)"),
                                 "rom_page": prop("integer", "For &8000-&BFFF: only while this paged ROM (0-15; 10 or 11 is BASIC) is selected")],
                                required: ["address"])
        )) { context, args in
            let kind: Breakpoint.Kind = switch args["type"]?.stringValue ?? "execute" {
            case "execute": .execute
            case "read": .read
            case "write": .write
            case "access": .access
            default: throw ToolFailure("type must be execute, read, write or access")
            }
            var romPage: UInt8?
            if let page = args["rom_page"]?.intValue {
                guard (0...15).contains(page) else { throw ToolFailure("rom_page must be 0-15") }
                romPage = UInt8(page)
            }
            let page = romPage
            return .text(try context.perform { session in
                let m = session.machine
                guard let start = try address(args, "address", in: m), (0...0xFFFF).contains(start) else {
                    throw ToolFailure("address must be 0-&FFFF")
                }
                let end = try address(args, "end", in: m) ?? start
                guard (0...0xFFFF).contains(end) else { throw ToolFailure("end must be 0-&FFFF") }
                let breakpoint = Breakpoint(kind: kind, start: UInt16(start), end: UInt16(end), romPage: page,
                                            condition: args["condition"]?.stringValue, hitTarget: args["hit_count"]?.intValue)
                do {
                    let added = try m.debugger.add(breakpoint)
                    return "breakpoint \(added.id): \(describe(added))"
                } catch {
                    throw ToolFailure("condition: \(error)")
                }
            })
        },

        Tool(definition: ToolDefinition(
            name: "list_breakpoints",
            description: "The breakpoints, with hit counts.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                let breakpoints = session.machine.debuggerIfCreated?.breakpoints ?? []
                return breakpoints.isEmpty ? "no breakpoints" : breakpoints.map { "\($0.id): \(describe($0))" }.joined(separator: "\n")
            })
        },

        Tool(definition: ToolDefinition(
            name: "delete_breakpoint",
            description: "Delete a breakpoint by ID, or all of them.",
            inputSchema: schema(["id": prop("integer", "Breakpoint ID"), "all": prop("boolean", "Delete them all")])
        )) { context, args in
            let id = args["id"]?.intValue
            let all = args["all"]?.boolValue ?? false
            guard id != nil || all else { throw ToolFailure("give id, or all: true") }
            return .text(try context.perform { session in
                let debugger = session.machine.debugger
                if all {
                    debugger.removeAllBreakpoints()
                    return "deleted all breakpoints"
                }
                guard let id, debugger.breakpoints.contains(where: { $0.id == id }) else { throw ToolFailure("no breakpoint \(id ?? 0)") }
                debugger.remove(id: id)
                return "deleted breakpoint \(id)"
            })
        },

        Tool(definition: ToolDefinition(
            name: "continue",
            description: "Run until a breakpoint or watchpoint hits (or max_seconds of emulated time). Also resumes after a stop. Returns where it stopped, the registers and the code there.",
            inputSchema: schema(["max_seconds": prop("number", "Longest to run (default 30)")])
        )) { context, args in
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 30
            return .text(try context.perform { session in
                debugSummary(session, reason: debugRun(session, .continue, maxSeconds: maxSeconds))
            })
        },

        Tool(definition: ToolDefinition(
            name: "pause",
            description: "Stop the machine in the debugger at the next instruction (as the debugger's Pause does), e.g. to look at what a running program is doing. Then step or continue.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                let debugger = session.machine.debugger
                debugger.pause()
                return debugSummary(session, reason: debugger.stopReason)
            })
        },

        Tool(definition: ToolDefinition(
            name: "step",
            description: "Step the CPU: instruction (into subroutines and interrupt handlers), over (a JSR runs to the next instruction), out (until the subroutine or interrupt handler returns), or to (until it's about to execute address). Repeats count times. Returns the registers and code.",
            inputSchema: schema(["kind": ["type": "string", "enum": ["instruction", "over", "out", "to"],
                                          "description": "What to step (default instruction)"] as JSONValue,
                                 "count": prop("integer", "How many (default 1, max 10000)"),
                                 "address": prop("string", "For kind to: where to run to"),
                                 "max_seconds": prop("number", "Longest per step (default 10)")])
        )) { context, args in
            let count = min(max(args["count"]?.intValue ?? 1, 1), 10_000)
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 10
            return .text(try context.perform { session in
                let m = session.machine
                let command: RunCommand
                switch args["kind"]?.stringValue ?? "instruction" {
                case "instruction": command = .stepInto
                case "over": command = .stepOver
                case "out": command = .stepOut
                case "to":
                    guard let target = try address(args, "address", in: m) else { throw ToolFailure("to needs an address") }
                    command = .runTo(UInt16(truncatingIfNeeded: target))
                default: throw ToolFailure("kind must be instruction, over, out or to")
                }
                var reason: StopReason?
                for _ in 0..<count {
                    reason = debugRun(session, command, maxSeconds: maxSeconds)
                    // A breakpoint, or the time limit, ends the run early.
                    if reason != .stepped { break }
                }
                return debugSummary(session, reason: reason)
            })
        },

        Tool(definition: ToolDefinition(
            name: "rewind",
            description: "Go back in time: by seconds (of emulated time), or to an exact cycle. History covers about the last 60 seconds. Running on afterwards replaces what came after.",
            inputSchema: schema(["seconds": prop("number", "How far back"),
                                 "cycle": prop("integer", "Or: the cycle to go to")])
        )) { context, args in
            let back = args["seconds"]?.doubleValue
            let cycle = args["cycle"]?.intValue
            guard back != nil || cycle != nil else { throw ToolFailure("give seconds or cycle") }
            return .text(try context.perform { session in
                let m = session.machine
                guard let rewinder = m.rewinder, let earliest = rewinder.earliestCycle else { throw ToolFailure("no rewind history") }
                let wanted = cycle.map { UInt64(max(0, $0)) } ?? UInt64(max(0, Int(m.cycles) - Int(back! * 2_000_000)))
                let target = max(wanted, earliest)
                guard target <= m.cycles else { throw ToolFailure("cycle \(target) hasn't happened yet (now \(m.cycles))") }
                // From a little before, so the TV has drawn the picture.
                do {
                    try rewinder.seek(to: max(earliest, target > 80_000 ? target - 80_000 : 0))
                } catch {
                    throw ToolFailure("\(error)")
                }
                if target > m.cycles {
                    m.run(cycles: Int(target - m.cycles))
                }
                return summary(session, extra: "now at cycle \(m.cycles) (history from cycle \(earliest))")
            })
        },

        Tool(definition: ToolDefinition(
            name: "trace",
            description: "Instruction trace: with enable, start recording the last N instructions (0 stops); otherwise show the last count recorded, with the registers before each.",
            inputSchema: schema(["enable": prop("integer", "Start recording this many instructions (0 to stop)"),
                                 "count": prop("integer", "Show the last this many (default 32)")])
        )) { context, args in
            let enable = args["enable"]?.intValue
            let count = min(max(args["count"]?.intValue ?? 32, 1), 10_000)
            return .text(try context.perform { session in
                let debugger = session.machine.debugger
                if let enable {
                    debugger.setTracing(capacity: max(0, min(enable, 10_000_000)))
                    return enable > 0 ? "tracing the last \(enable) instructions" : "tracing off"
                }
                guard debugger.tracing else { return "tracing is off; call trace with enable first" }
                let disassembler = M6502Disassembler(variant: .nmos)
                let lines = debugger.trace.last(count).map { e -> String in
                    let text = disassembler.disassemble(at: e.pc) { a in
                        let offset = Int(a &- e.pc)
                        return offset < e.bytes.count ? e.bytes[offset] : 0
                    }.text
                    return "\(e.cycle)  \(hex(e.pc, 4))  \(text.padding(toLength: 16, withPad: " ", startingAt: 0)) \(e.registerText)"
                }
                return lines.isEmpty ? "nothing traced yet" : lines.joined(separator: "\n")
            })
        },

        Tool(definition: ToolDefinition(
            name: "hardware_state",
            description: "Every device's state, as the debugger's Hardware pane shows it: the ULA (screen mode and start, the beam, interrupts, the paged ROM, the palette), its sound and cassette side, the memory upgrade, and the Plus 1, Plus 3 (WD1770 and drives) and ROMBox if fitted.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                session.machine.hardwareState.map { section in
                    section.name + ":\n" + section.rows.map { "  \($0.label): \($0.value)" }.joined(separator: "\n")
                }.joined(separator: "\n")
            })
        },
    ]
}
