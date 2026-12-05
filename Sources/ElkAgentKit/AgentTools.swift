import ElkCapture
import ElkCore
import ElkHost
import Foundation
import Synchronization

/// A tool's result, in MCP's content model.
public struct ToolResult: Sendable {
    public enum Content: Sendable {
        case text(String)
        case png(Data)
    }

    public var content: [Content]
    public var isError: Bool

    public static func text(_ text: String) -> ToolResult { ToolResult(content: [.text(text)], isError: false) }
    public static func error(_ text: String) -> ToolResult { ToolResult(content: [.text(text)], isError: true) }
}

public struct ToolDefinition: Sendable {
    public var name: String
    public var description: String
    public var inputSchema: JSONValue
}

struct ToolFailure: Error {
    var message: String
    init(_ message: String) { self.message = message }
}

/// The tools an agent uses to drive an Electron. All time is emulated time,
/// so waits are exact and run as fast as the host can manage. (After
/// MacBeeb's.)
public final class AgentTools: Sendable {
    /// The machine calls drive, found when each is made (in the app, the
    /// window in front).
    let context: @Sendable () -> MachineContext?
    /// Named in-memory snapshots, for quick experiments.
    static let slots = Mutex<[String: SaveStateFile]>([:])

    public init(context: MachineContext) {
        self.context = { context }
    }

    public init(context: @escaping @Sendable () -> MachineContext?) {
        self.context = context
    }

    public func call(_ name: String, arguments: JSONValue) -> ToolResult {
        guard let tool = Self.tools.first(where: { $0.definition.name == name }) else {
            return .error("unknown tool \(name)")
        }
        guard let context = context() else {
            return .error("no_machine: there's no Electron window open")
        }
        do {
            return try tool.run(context, arguments)
        } catch let failure as ToolFailure {
            return .error(failure.message)
        } catch {
            return .error("\(error)")
        }
    }

    /// Every tool.
    public static var definitions: [ToolDefinition] {
        tools.map(\.definition)
    }

    struct Tool: Sendable {
        var definition: ToolDefinition
        var run: @Sendable (MachineContext, JSONValue) throws -> ToolResult
    }

    static func schema(_ properties: [String: JSONValue] = [:], required: [String] = []) -> JSONValue {
        .object([
            "type": "object",
            "properties": .object(properties),
            "required": .array(required.map { .string($0) }),
        ])
    }

    static func prop(_ type: String, _ description: String) -> JSONValue {
        ["type": .string(type), "description": .string(description)]
    }

    static let resumeProperty = prop("boolean", "If the debugger has stopped the machine, carry on from the stop first (default true; breakpoints can stop it again). false leaves it stopped, so time doesn't pass")

    /// Clears a debugger stop, unless the tool's `resume` argument is false.
    static func resumeIfStopped(_ session: MachineSession, _ resume: Bool) {
        if resume {
            session.machine.debuggerIfCreated?.resume()
        }
    }

    static let keepDebuggerProperty = prop("boolean", "Keep the breakpoints and trace setting (default true)")

    /// Swaps in a restored machine, with the old one's breakpoints if
    /// `keepDebugger`.
    static func replace(_ session: MachineSession, with machine: Electron, keepDebugger: Bool) {
        if keepDebugger, let debugger = session.machine.debuggerIfCreated {
            machine.debugger.adopt(debugger)
        }
        session.replace(with: machine)
    }

    /// A TV that's just been attached (after restore_snapshot, load_state or
    /// a power cycle) has no picture until the machine draws one. This runs
    /// a copy of the machine to get it, leaving the real one where it was.
    /// `holdingCPU` halts the copy's CPU first, so the frame shows screen
    /// memory as it is now.
    static func nextFrame(of machine: Electron, holdingCPU: Bool = false) throws -> TVOutput {
        let copy = try SaveStateFile(machine).makeMachine()
        if holdingCPU {
            copy.cpu.halt()
        }
        let tv = TVOutput()
        copy.tv = tv
        // A new TV's first frame is blank (it starts in vertical retrace)
        // and its second starts wherever the beam was: the third is whole.
        var cycles = 0
        while tv.frameCount < 3 && cycles < 2_000_000 {
            copy.run(cycles: 10_000)
            cycles += 10_000
        }
        return tv
    }

    static func seconds(_ cycles: UInt64, _ places: Int = 2) -> String {
        String(format: "%.\(places)f", Double(cycles) / 2_000_000)
    }

    /// Screen text plus the state an agent needs to know what happened.
    static func summary(_ session: MachineSession, extra: String = "") -> String {
        var lines = session.machine.screenText()
        while lines.last?.isEmpty == true { lines.removeLast() }
        var notes = extra
        if let reason = session.machine.debuggerIfCreated?.stopReason {
            notes += (notes.isEmpty ? "" : "\n") + "(stopped in the debugger: \(reason); continue or step to go on)"
        }
        return (notes.isEmpty ? "" : notes + "\n") + "[t=\(seconds(session.machine.cycles))s] screen:\n" + lines.joined(separator: "\n")
    }

    static let tools: [Tool] = coreTools + mediaTools + libraryTools + debugTools + hardwareTools

    // MARK: Keys

    /// Agents' key names: the Electron's (ElkKey.named), and F0-F9 for FUNC
    /// with a digit (the BBC's function keys, *KEY0-9).
    static func keys(named name: String) -> [ElkKey]? {
        let upper = name.uppercased()
        if upper.count == 2, upper.first == "F", let digit = upper.last?.wholeNumberValue {
            return [.capsLockFunc, digit == 0 ? .digit0 : ElkKey.digits[digit - 1]]
        }
        return ElkKey.named(name).map { [$0] }
    }

    static func keys(_ value: JSONValue?) throws -> [ElkKey] {
        try (value?.arrayValue ?? []).flatMap { item -> [ElkKey] in
            guard let name = item.stringValue, let keys = keys(named: name) else {
                throw ToolFailure("unknown key \(item.stringValue ?? "\(item)") (names: RETURN SPACE SHIFT CTRL FUNC ESCAPE DELETE COPY CAPSLOCK UP DOWN LEFT RIGHT BREAK F0-F9, or a character)")
            }
            return keys
        }
    }

    static let keyNames = "RETURN SPACE SHIFT CTRL FUNC ESCAPE DELETE COPY CAPSLOCK (FUNC on the Electron's keyboard; with SHIFT it's CAPS LK) UP DOWN LEFT RIGHT BREAK, or a single character (its key, unshifted: \"A\", \"1\", \":\"). The Electron has no function keys: F0-F9 here press FUNC with that digit, which is what the Electron does for *KEY0-9"

    static let coreTools: [Tool] = [
        Tool(definition: ToolDefinition(
            name: "get_status",
            description: "Machine state: the hardware fitted, emulated time, CPU registers, screen mode, discs and tape, whether it's recording and whether it runs between tool calls.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                let m = session.machine, cpu = m.cpu
                var lines = ["machine: Acorn Electron (OS 1.00, BASIC 2)" + (hardwareSummary(m.configuration).map { " with \($0)" } ?? "")]
                lines.append("emulated time: \(seconds(m.cycles, 3))s")
                lines.append("PC=&\(hex(m.instructionAddress, 4)) A=&\(hex(cpu.a)) X=&\(hex(cpu.x)) Y=&\(hex(cpu.y)) S=&\(hex(cpu.s)) P=&\(hex(cpu.p))")
                lines.append("screen mode: \(m.peek(0x355) & 7)")
                lines += driveLines(m)
                lines.append("tape: " + (m.tape.map { "\(String(format: "%.1f", $0.elapsed))s of \(String(format: "%.1f", $0.duration))s, motor \(m.ula.motorOn ? "on" : "off")" } ?? "none"))
                lines.append("recording: \(session.isRecording)")
                lines.append("between tool calls: \(session.heldBetweenCalls ? "held still" : "runs in real time")")
                if let reason = m.debuggerIfCreated?.stopReason {
                    lines.append("stopped in the debugger: \(reason)")
                }
                return lines.joined(separator: "\n")
            })
        },

        Tool(definition: ToolDefinition(
            name: "set_real_time",
            description: "Whether the machine runs in real time between tool calls (in the app, it does to begin with, so people can watch and play). Turn it off to make experiments exact: the machine then moves only during tool calls, so e.g. restore_snapshot then press_keys replays cycle for cycle. The app's window shows the machine is held; it's let go when you disconnect. A headless machine only ever runs during tool calls.",
            inputSchema: schema(["on": prop("boolean", "true: run in real time between calls; false: hold still")], required: ["on"])
        )) { context, args in
            guard let on = args["on"]?.boolValue else { throw ToolFailure("on is required") }
            return .text(try context.perform { session in
                guard session.runsBetweenCalls else {
                    return "this machine is headless: it only runs during tool calls anyway"
                }
                session.heldBetweenCalls = !on
                return on ? "running in real time between tool calls" : "held still between tool calls"
            })
        },

        Tool(definition: ToolDefinition(
            name: "power_cycle",
            description: "Switch the Electron off and on again, with the same hardware (set_hardware changes it). Discs and the tape stay in; breakpoints are kept. Runs until the BASIC prompt.",
            inputSchema: schema(["max_seconds": prop("number", "Longest to wait for the prompt (default 10)")])
        )) { context, args in
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 10
            return .text(try context.perform { session in
                session.powerCycle()
                runUntilIdle(session, maxSeconds: maxSeconds)
                return summary(session)
            })
        },

        Tool(definition: ToolDefinition(
            name: "press_break",
            description: "Press BREAK (a soft reset; BASIC programs survive with OLD). With shift=true, SHIFT-BREAK boots the disc in drive 0 (or a cartridge that boots). With ctrl=true, CTRL-BREAK: a hard reset, as at power on. With key, BREAK holding that key instead (a filing system's letter: A for ADFS, D for DFS, T for the tape). Then runs until the machine waits for input (up to max_seconds).",
            inputSchema: schema(["shift": prop("boolean", "Hold SHIFT to boot"),
                                 "ctrl": prop("boolean", "Hold CTRL: a hard reset"),
                                 "key": prop("string", "Or hold this key (e.g. \"A\", \"D\", \"T\")"),
                                 "max_seconds": prop("number", "Longest to wait for input (default 30)"),
                                 "resume": resumeProperty])
        )) { context, args in
            let shift = args["shift"]?.boolValue ?? false
            let ctrl = args["ctrl"]?.boolValue ?? false
            var held: ElkKey? = shift ? .shift : ctrl ? .ctrl : nil
            if let name = args["key"]?.stringValue {
                guard held == nil else { throw ToolFailure("one of shift, ctrl and key") }
                guard let key = ElkKey.named(name), key != .breakKey else { throw ToolFailure("unknown key \(name)") }
                held = key
            }
            guard !(shift && ctrl) else { throw ToolFailure("shift or ctrl, not both") }
            let holding = held
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 30
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                if let holding { session.machine.breakHolding(holding) } else { session.machine.pressBreak() }
                session.advance(seconds: 0.5)
                let idle = runUntilIdle(session, maxSeconds: maxSeconds)
                return summary(session, extra: idle ? "" : "(still running after \(maxSeconds)s)")
            })
        },

        Tool(definition: ToolDefinition(
            name: "run_command",
            description: "Enter a line (BASIC or a * command) as if typed, fast, then run until the machine waits for input again. Returns the text the OS printed, and the screen. Use \\n in text for several lines; a final Return is added.",
            inputSchema: schema(["text": prop("string", "e.g. PRINT 6*7, CHAIN \"GAME\", *CAT"),
                                 "max_seconds": prop("number", "Longest to wait (default 30)"),
                                 "resume": resumeProperty],
                                required: ["text"])
        )) { context, args in
            guard let text = args["text"]?.stringValue else { throw ToolFailure("text is required") }
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 30
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                let m = session.machine
                m.capturedOutput = []
                m.captureOutput = true
                defer { m.captureOutput = false }
                m.paste(text.hasSuffix("\n") ? text : text + "\n")
                let idle = runUntilIdle(session, maxSeconds: maxSeconds)
                let output = printable(m.capturedOutput)
                return summary(session, extra: "output:\n" + output + (idle ? "" : "\n(still running after \(maxSeconds)s)"))
            })
        },

        Tool(definition: ToolDefinition(
            name: "type_text",
            description: "Type text through the keyboard, key by key at a realistic speed (40ms per key, SHIFT as needed; the Electron starts with CAPS LK on, which is allowed for). Use for programs that read the keyboard directly; for commands, run_command is faster. \\n is Return. Then runs for settle_seconds.",
            inputSchema: schema(["text": prop("string", "Text to type"),
                                 "settle_seconds": prop("number", "Time to run after typing (default 0.5)"),
                                 "resume": resumeProperty],
                                required: ["text"])
        )) { context, args in
            guard let text = args["text"]?.stringValue else { throw ToolFailure("text is required") }
            let settle = args["settle_seconds"]?.doubleValue ?? 0.5
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                session.machine.type(text)
                _ = session.advance(until: { !session.machine.isTyping }, maxSeconds: 600)
                session.advance(seconds: settle)
                return summary(session)
            })
        },

        Tool(definition: ToolDefinition(
            name: "press_keys",
            description: "Hold keys down together, then release: e.g. [\"SHIFT\",\"A\"], [\"CTRL\",\"G\"], [\"ESCAPE\"], [\"FUNC\",\"P\"] (FUNC with a letter types the BASIC keyword on its key: PLOT). They go down in the order given, 20ms apart, so put modifiers first. Names: \(keyNames).",
            inputSchema: schema(["keys": ["type": "array", "items": ["type": "string"], "description": "Key names"],
                                 "hold_seconds": prop("number", "How long to hold them (default 0.1)"),
                                 "settle_seconds": prop("number", "Time to run after release (default 0.2)"),
                                 "resume": resumeProperty],
                                required: ["keys"])
        )) { context, args in
            let keys = try keys(args["keys"])
            guard !keys.isEmpty else { throw ToolFailure("keys is required") }
            let hold = args["hold_seconds"]?.doubleValue ?? 0.1
            let settle = args["settle_seconds"]?.doubleValue ?? 0.2
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                // One after another, as fingers do: the Electron's OS reads
                // FUNC (and CTRL and SHIFT) only if it's down by the time it
                // sees the key.
                for (index, key) in keys.enumerated() {
                    if index > 0 { session.advance(seconds: 0.02) }
                    session.machine.setKey(key, down: true)
                }
                session.advance(seconds: hold)
                for key in keys.reversed() { session.machine.setKey(key, down: false) }
                session.advance(seconds: settle)
                return summary(session)
            })
        },

        Tool(definition: ToolDefinition(
            name: "key_sequence",
            description: "Press and release keys on a timeline, in one call, exactly repeatably (e.g. hold a direction while tapping fire). Each event is at a time from the start (at_frame, 50 a second, or at_seconds), and puts keys down and/or up. Keys can overlap. Any still down at the end are released then, unless keep_held. Key names as for press_keys. Stops early if the debugger stops the machine.",
            inputSchema: schema(["events": ["type": "array",
                                            "items": ["type": "object",
                                                      "properties": ["at_frame": prop("number", "When, in frames (1/50s) from the start"),
                                                                     "at_seconds": prop("number", "Or: when, in seconds from the start"),
                                                                     "down": ["type": "array", "items": ["type": "string"], "description": "Keys to press"],
                                                                     "up": ["type": "array", "items": ["type": "string"], "description": "Keys to release"]]],
                                            "description": "The events, e.g. [{\"at_frame\":0,\"down\":[\"Z\"]},{\"at_frame\":5,\"down\":[\"RETURN\"]},{\"at_frame\":20,\"up\":[\"Z\",\"RETURN\"]}]"] as JSONValue,
                                 "settle_seconds": prop("number", "Time to run after the last event (default 0.2)"),
                                 "keep_held": prop("boolean", "Leave keys that are still down held (default false)"),
                                 "resume": resumeProperty],
                                required: ["events"])
        )) { context, args in
            guard let events = args["events"]?.arrayValue, !events.isEmpty else { throw ToolFailure("events is required") }
            let timeline = try events.enumerated().map { index, event -> (cycles: Int, down: [ElkKey], up: [ElkKey]) in
                guard let seconds = event["at_seconds"]?.doubleValue ?? event["at_frame"]?.doubleValue.map({ $0 / 50 }),
                      seconds >= 0 && seconds <= 3600 else {
                    throw ToolFailure("event \(index) needs at_frame or at_seconds (0-3600s)")
                }
                return (Int(seconds * 2_000_000), try keys(event["down"]), try keys(event["up"]))
            }.enumerated().sorted { ($0.element.cycles, $0.offset) < ($1.element.cycles, $1.offset) }.map(\.element)
            let settle = args["settle_seconds"]?.doubleValue ?? 0.2
            let keepHeld = args["keep_held"]?.boolValue ?? false
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                let m = session.machine
                let start = m.cycles
                var held: [ElkKey] = []
                var stopped = false
                for event in timeline {
                    let target = start + UInt64(event.cycles)
                    while m.cycles < target && !m.isStoppedByDebugger {
                        session.advance(cycles: Int(target - m.cycles))
                    }
                    if m.isStoppedByDebugger {
                        stopped = true
                        break
                    }
                    for key in event.up {
                        m.setKey(key, down: false)
                        held.removeAll { $0 == key }
                    }
                    for key in event.down where !held.contains(key) {
                        m.setKey(key, down: true)
                        held.append(key)
                    }
                }
                if !keepHeld {
                    for key in held.reversed() { m.setKey(key, down: false) }
                }
                if !stopped { session.advance(seconds: settle) }
                var notes: [String] = []
                if stopped { notes.append("stopped before the last events") }
                if keepHeld && !held.isEmpty { notes.append("still held: " + held.map(\.name).joined(separator: ", ")) }
                return summary(session, extra: notes.joined(separator: "\n"))
            })
        },

        Tool(definition: ToolDefinition(
            name: "run",
            description: "Run the machine for some emulated time (seconds, or frames at 50 per second). Runs faster than real time.",
            inputSchema: schema(["seconds": prop("number", "Emulated seconds"),
                                 "frames": prop("integer", "Frames (1/50s each)"),
                                 "resume": resumeProperty])
        )) { context, args in
            let seconds = args["seconds"]?.doubleValue ?? (args["frames"]?.doubleValue).map { $0 / 50 } ?? 1
            guard seconds >= 0 && seconds <= 3600 else { throw ToolFailure("seconds must be 0-3600") }
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                session.advance(seconds: seconds)
                return summary(session)
            })
        },

        Tool(definition: ToolDefinition(
            name: "run_until_idle",
            description: "Run until the machine is waiting for input (at the BASIC prompt or an INPUT, or a program polling the keyboard with the screen still for half a second), or max_seconds pass.",
            inputSchema: schema(["max_seconds": prop("number", "Longest to run (default 30)"), "resume": resumeProperty])
        )) { context, args in
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 30
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                let idle = runUntilIdle(session, maxSeconds: maxSeconds)
                return summary(session, extra: idle ? "waiting for input" : "still running after \(maxSeconds)s")
            })
        },

        Tool(definition: ToolDefinition(
            name: "run_until_address",
            description: "Run until the CPU is about to execute the instruction at an address (e.g. \"&0E00\"), or max_seconds pass.",
            inputSchema: schema(["address": prop("string", "Address: &1900, $1900, 0x1900, decimal, or an expression"),
                                 "max_seconds": prop("number", "Longest to run (default 30)"),
                                 "resume": resumeProperty],
                                required: ["address"])
        )) { context, args in
            let maxSeconds = args["max_seconds"]?.doubleValue ?? 30
            let resume = args["resume"]?.boolValue ?? true
            return .text(try context.perform { session in
                resumeIfStopped(session, resume)
                let m = session.machine
                guard let address = try address(args, "address", in: m), (0...0xFFFF).contains(address) else {
                    throw ToolFailure("address must be 0-&FFFF")
                }
                let target = UInt16(address)
                m.watch(address: target)
                defer { m.watch(address: nil) }
                let reached = session.advance(until: { m.reachedWatchAddress }, maxSeconds: maxSeconds)
                return summary(session, extra: reached ? "reached &\(hex(target, 4))" : "didn't reach &\(hex(target, 4)) in \(maxSeconds)s")
            })
        },

        Tool(definition: ToolDefinition(
            name: "screenshot",
            description: "The screen as a PNG image (736x576, each scanline doubled). source tv (default) is the last complete field: it doesn't change while the debugger has the machine stopped. beam is the field being drawn, as far as the beam has got (the rest is the field before): frame-exact at a breakpoint. memory draws screen memory as it is now, as a whole frame, with the CPU held still (the machine itself doesn't move). Straight after restore_snapshot, load_state or power_cycle, before the machine has drawn a frame, tv is the frame the machine is about to draw.",
            inputSchema: schema(["source": ["type": "string", "enum": ["tv", "beam", "memory"],
                                            "description": "What to show (default tv)"] as JSONValue,
                                 "path": prop("string", "Also write the PNG to this file")])
        )) { context, args in
            let source = args["source"]?.stringValue ?? "tv"
            guard ["tv", "beam", "memory"].contains(source) else { throw ToolFailure("source must be tv, beam or memory") }
            let png = try context.perform { session -> Data? in
                switch source {
                case "beam":
                    return Screenshot.png(pixels: session.tv.currentFrame, width: TVOutput.width, height: TVOutput.height)
                case "memory":
                    return Screenshot.png(try nextFrame(of: session.machine, holdingCPU: true))
                default:
                    return Screenshot.png(session.tv.frameCount > 0 ? session.tv : try nextFrame(of: session.machine))
                }
            }
            guard let png else { throw ToolFailure("no frame yet") }
            var content: [ToolResult.Content] = [.png(png)]
            if let path = args["path"]?.stringValue {
                let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
                try png.write(to: url)
                content.append(.text("wrote \(url.path)"))
            }
            return ToolResult(content: content, isError: false)
        },

        Tool(definition: ToolDefinition(
            name: "read_screen_text",
            description: "The text on the screen, in any mode (each character cell is matched against the OS font, in any colours; ? marks cells that aren't characters).",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                var lines = session.machine.screenText()
                while lines.last?.isEmpty == true { lines.removeLast() }
                return lines.joined(separator: "\n")
            })
        },

        Tool(definition: ToolDefinition(
            name: "save_snapshot",
            description: "Remember the machine's exact state under a name (in memory), to come back to with restore_snapshot. Restoring continues exactly, cycle for cycle: good for trying things.",
            inputSchema: schema(["name": prop("string", "Snapshot name (default \"default\")")])
        )) { context, args in
            let name = args["name"]?.stringValue ?? "default"
            let file = try context.perform { session in SaveStateFile(session.machine) }
            slots.withLock { $0[name] = file }
            return .text("saved snapshot \"\(name)\" at t=\(seconds(file.snapshot.cycles))s")
        },

        Tool(definition: ToolDefinition(
            name: "restore_snapshot",
            description: "Go back to a snapshot taken with save_snapshot (machine, hardware, memory, discs and tape). The debugger's breakpoints stay as they are. In the app, the machine runs on in real time between tool calls unless set_real_time has turned that off: do so for an exact replay.",
            inputSchema: schema(["name": prop("string", "Snapshot name (default \"default\")"),
                                 "keep_debugger": keepDebuggerProperty])
        )) { context, args in
            let name = args["name"]?.stringValue ?? "default"
            guard let file = slots.withLock({ $0[name] }) else { throw ToolFailure("no snapshot named \(name)") }
            let keep = args["keep_debugger"]?.boolValue ?? true
            return .text(try context.perform { session in
                replace(session, with: try file.makeMachine(), keepDebugger: keep)
                return summary(session, extra: "restored \"\(name)\"")
            })
        },

        Tool(definition: ToolDefinition(
            name: "save_state",
            description: "Save the machine's exact state (including its hardware, ROMs, discs and tape) to a .\(SaveStateFile.fileExtension) file, which the MacElk app opens too.",
            inputSchema: schema(["path": prop("string", "Output path")], required: ["path"])
        )) { context, args in
            guard let path = args["path"]?.stringValue else { throw ToolFailure("path is required") }
            let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
            let data = try context.perform { session in try SaveStateFile(session.machine).data() }
            try data.write(to: url, options: .atomic)
            return .text("saved \(data.count) bytes to \(url.path)")
        },

        Tool(definition: ToolDefinition(
            name: "load_state",
            description: "Load a .\(SaveStateFile.fileExtension) file, replacing the machine (and its hardware). The debugger's breakpoints stay as they are.",
            inputSchema: schema(["path": prop("string", "Path to the .\(SaveStateFile.fileExtension) file"),
                                 "keep_debugger": keepDebuggerProperty], required: ["path"])
        )) { context, args in
            guard let path = args["path"]?.stringValue else { throw ToolFailure("path is required") }
            let file = try SaveStateFile(data: Data(contentsOf: URL(fileURLWithPath: (path as NSString).expandingTildeInPath)))
            let keep = args["keep_debugger"]?.boolValue ?? true
            return .text(try context.perform { session in
                replace(session, with: try file.makeMachine(), keepDebugger: keep)
                return summary(session, extra: "loaded state from \(file.created)")
            })
        },

        Tool(definition: ToolDefinition(
            name: "start_recording",
            description: "Start recording video and sound to a movie file (.mp4 is H.264; .mov is ProRes). Time is emulated time, so recordings play at the right speed even though emulation runs faster.",
            inputSchema: schema(["path": prop("string", "Output file path")], required: ["path"])
        )) { context, args in
            guard let path = args["path"]?.stringValue else { throw ToolFailure("path is required") }
            let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
            let codec: VideoRecorder.Codec = url.pathExtension.lowercased() == "mov" ? .proRes : .h264
            return .text(try context.perform { session in
                try session.startRecording(to: url, codec: codec)
                return "recording to \(url.path)"
            })
        },

        Tool(definition: ToolDefinition(
            name: "stop_recording",
            description: "Stop recording and finish the movie file.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in
                guard session.isRecording else { return "not recording" }
                try session.stopRecording()
                return "recording finished"
            })
        },
    ]

    // MARK: Helpers

    /// Runs through the session (so recording and the display keep up)
    /// until the machine waits for input.
    @discardableResult
    static func runUntilIdle(_ session: MachineSession, maxSeconds: Double) -> Bool {
        let m = session.machine
        m.watchForIdle(true)
        let idle = session.advance(until: { m.reachedIdle }, maxSeconds: maxSeconds)
        m.watchForIdle(false)
        if idle {
            session.advance(seconds: 0.01)
        }
        return idle
    }

    static func printable(_ bytes: [UInt8]) -> String {
        var text = ""
        for byte in bytes {
            switch byte {
            case 13: text.append("\n")
            case 10: break
            case 32..<127: text.append(Character(UnicodeScalar(byte)))
            default: break
            }
        }
        return text
    }

    static func hexDump(_ bytes: [UInt8], address: Int) -> String {
        stride(from: 0, to: bytes.count, by: 16).map { offset in
            let row = bytes[offset..<min(offset + 16, bytes.count)]
            let hexBytes = row.map { hex($0) }.joined(separator: " ")
            let ascii = String(row.map { $0 >= 32 && $0 < 127 ? Character(UnicodeScalar($0)) : "." })
            return "\(hex(UInt16(truncatingIfNeeded: address + offset), 4))  \(hexBytes.padding(toLength: 47, withPad: " ", startingAt: 0))  \(ascii)"
        }.joined(separator: "\n")
    }
}

func hex(_ value: UInt8) -> String { hex(UInt16(value), 2) }

func hex(_ value: UInt16, _ width: Int) -> String {
    let digits = String(value, radix: 16, uppercase: true)
    return String(repeating: "0", count: max(0, width - digits.count)) + digits
}
