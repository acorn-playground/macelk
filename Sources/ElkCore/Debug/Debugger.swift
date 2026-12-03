// Breakpoints, watchpoints, stepping and tracing for the Electron's 6502.
// (After MacBeeb's, without its second processors, BASIC debugger,
// profiler and symbol files.)
//
// The machine calls in only while something is set (an enabled breakpoint,
// a step in progress, tracing): otherwise `Electron.debugHooks` is false
// and an idle debugger costs one test per bus access. Stops happen on the
// exact cycle: for an execute breakpoint, the cycle the opcode is fetched,
// so the CPU is about to execute it; for a read or write, the cycle of the
// access, mid-instruction.
//
// A stop is sticky: the machine won't run again until `resume()` (or a new
// command). Rewind replays are ignored, so going back in time doesn't
// stop on, or count, breakpoints.

public struct Breakpoint: Codable, Sendable, Equatable, Identifiable {
    public struct Kind: OptionSet, Codable, Sendable, Hashable {
        public let rawValue: UInt8
        public init(rawValue: UInt8) { self.rawValue = rawValue }
        public static let execute = Kind(rawValue: 1)
        public static let read = Kind(rawValue: 2)
        public static let write = Kind(rawValue: 4)
        public static let access: Kind = [.read, .write]
    }

    public var id: Int
    public var kind: Kind
    public var start: UInt16
    public var end: UInt16
    /// Only while this paged ROM is selected (for &8000-&BFFF): the ULA's
    /// ROM page, 0-15 (10 or 11 is BASIC).
    public var romPage: UInt8?
    /// Only stop when this expression is true (see `DebugExpression`).
    public var condition: String?
    /// Only stop once hit this many times.
    public var hitTarget: Int?
    public var enabled = true
    public var hitCount = 0

    public init(id: Int = 0, kind: Kind = .execute, start: UInt16, end: UInt16? = nil, romPage: UInt8? = nil,
                condition: String? = nil, hitTarget: Int? = nil, enabled: Bool = true) {
        self.id = id
        self.kind = kind
        self.start = start
        self.end = end ?? start
        self.romPage = romPage
        self.condition = condition
        self.hitTarget = hitTarget
        self.enabled = enabled
    }

    /// Whether the breakpoint's range includes `address` (a range can wrap
    /// past &FFFF).
    public func covers(_ address: UInt16) -> Bool {
        start <= end ? (start...end).contains(address) : address >= start || address <= end
    }

    /// E.g. "exec &1900", "write &0070-&007F".
    public var summary: String {
        let what = kind == .execute ? "exec" : kind == .read ? "read" : kind == .write ? "write"
            : kind == .access ? "r/w" : "exec/data"
        return "\(what) &\(hexDigits(start, 4))" + (end != start ? "-&\(hexDigits(end, 4))" : "")
    }
}

public enum StopReason: Equatable, Sendable, CustomStringConvertible {
    case breakpoint(id: Int, address: UInt16, kind: Breakpoint.Kind)
    /// A step (or run to an address) finished.
    case stepped
    /// Stopped on request (Pause in the debugger).
    case requested

    public var description: String {
        switch self {
        case .breakpoint(let id, let address, let kind):
            let what = kind == .execute ? "execute" : kind == .read ? "read" : "write"
            return "breakpoint \(id) (\(what) &\(hexDigits(address, 4)))"
        case .stepped: return "step finished"
        case .requested: return "paused"
        }
    }
}

/// What the debugger can have the machine do.
public enum RunCommand: Equatable, Sendable {
    /// Run until a breakpoint.
    case `continue`
    /// To the next instruction (into a subroutine or interrupt handler).
    case stepInto
    /// Over a JSR (to the instruction after it, at the same stack depth);
    /// otherwise as `stepInto`.
    case stepOver
    /// Until the current subroutine (or interrupt handler) returns: the
    /// first instruction with the stack shallower than now.
    case stepOut
    /// Until the CPU is about to execute the instruction at an address.
    case runTo(UInt16)
    /// To the next instruction, as a stop on request.
    case pause
}

/// An instruction that ran, with the registers as it started.
public struct TraceEntry: Sendable, Equatable {
    public var cycle: UInt64
    public var pc: UInt16
    public var a, x, y, s, p: UInt8
    /// The instruction's bytes when it ran (an instruction is at most 3).
    public var bytes: [UInt8]

    /// The registers, e.g. "A=12 X=34 Y=56 S=F0 nv-bdIzc".
    public var registerText: String {
        let flags = zip("NV-BDIZC", (0..<8).reversed()).map { ch, bit in
            p & 1 << bit != 0 ? ch : Character(ch.lowercased())
        }
        return "A=\(hexDigits(UInt16(a), 2)) X=\(hexDigits(UInt16(x), 2)) Y=\(hexDigits(UInt16(y), 2)) "
            + "S=\(hexDigits(UInt16(s), 2)) \(String(flags))"
    }
}

/// The last `capacity` instructions, in a ring.
public struct TraceBuffer: Sendable {
    public let capacity: Int
    private var entries: [TraceEntry] = []
    private var next = 0

    public init(capacity: Int) {
        self.capacity = max(1, capacity)
        entries.reserveCapacity(min(self.capacity, 4096))
    }

    mutating func append(_ entry: TraceEntry) {
        if entries.count < capacity {
            entries.append(entry)
        } else {
            entries[next] = entry
        }
        next = (next + 1) % capacity
    }

    /// The newest `count` entries, oldest first.
    public func last(_ count: Int) -> [TraceEntry] {
        let n = min(count, entries.count)
        if entries.count < capacity {
            return Array(entries.suffix(n))
        }
        return (0..<n).map { entries[(next - n + $0 + capacity) % capacity] }
    }

    public var count: Int { entries.count }
}

public final class Debugger {
    unowned let machine: Electron

    public private(set) var breakpoints: [Breakpoint] = []
    private var nextBreakpointID = 1
    private var conditions: [Int: DebugExpression] = [:]
    /// Per address: the kinds of the enabled breakpoints that cover it, so
    /// most accesses are dismissed with one look.
    private var flags = [UInt8](repeating: 0, count: 0x10000)

    public private(set) var stopReason: StopReason?
    /// Counts stops, so two in a row for the same reason can be told apart.
    public private(set) var stopCount = 0
    private var command: RunCommand?
    private var stepTarget: UInt16 = 0
    private var stepStack: UInt8 = 0

    /// Opcode fetches seen (while the hooks are on), and the instruction a
    /// data breakpoint last stopped in: read-modify-write instructions
    /// write twice, but one stop per instruction is enough.
    private var fetches = 0
    private var lastDataStop: (address: UInt16, fetch: Int)?

    public private(set) var trace = TraceBuffer(capacity: 1)
    public private(set) var tracing = false

    init(machine: Electron) {
        self.machine = machine
    }

    // MARK: Breakpoints

    /// Adds a breakpoint; returns it with its ID. Throws if its condition
    /// doesn't parse.
    @discardableResult
    public func add(_ breakpoint: Breakpoint) throws(DebugExpression.ParseError) -> Breakpoint {
        var b = breakpoint
        if let condition = b.condition {
            conditions[nextBreakpointID] = try DebugExpression(condition)
        }
        b.id = nextBreakpointID
        b.hitCount = 0
        nextBreakpointID += 1
        breakpoints.append(b)
        updateFlags()
        return b
    }

    /// Replaces a breakpoint (the one with the same ID), keeping its hit
    /// count.
    public func update(_ breakpoint: Breakpoint) throws(DebugExpression.ParseError) {
        guard let index = breakpoints.firstIndex(where: { $0.id == breakpoint.id }) else { return }
        if let condition = breakpoint.condition {
            conditions[breakpoint.id] = try DebugExpression(condition)
        } else {
            conditions[breakpoint.id] = nil
        }
        var b = breakpoint
        b.hitCount = breakpoints[index].hitCount
        breakpoints[index] = b
        updateFlags()
    }

    public func remove(id: Int) {
        breakpoints.removeAll { $0.id == id }
        conditions[id] = nil
        updateFlags()
    }

    public func removeAllBreakpoints() {
        breakpoints = []
        conditions = [:]
        updateFlags()
    }

    /// Adds an execute breakpoint at `address`, or removes the ones there.
    public func toggleBreakpoint(at address: UInt16) {
        let existing = breakpoints.filter { $0.kind == .execute && $0.start == address && $0.end == address }
        if existing.isEmpty {
            // No condition, so this can't fail.
            _ = try? add(Breakpoint(start: address))
        } else {
            for b in existing { remove(id: b.id) }
        }
    }

    private func updateFlags() {
        flags = [UInt8](repeating: 0, count: 0x10000)
        for b in breakpoints where b.enabled {
            var address = b.start
            while true {
                flags[Int(address)] |= b.kind.rawValue
                if address == b.end { break }
                address &+= 1
            }
        }
        updateHooks()
    }

    private func updateHooks() {
        machine.debugHooks = command != nil || tracing || breakpoints.contains { $0.enabled }
    }

    /// Takes on `other`'s breakpoints (with their hit counts) and tracing:
    /// the old machine's, when a power cycle or save state replaces it. Not
    /// its stop.
    public func adopt(_ other: Debugger) {
        breakpoints = other.breakpoints
        nextBreakpointID = other.nextBreakpointID
        conditions = other.conditions
        if other.tracing {
            setTracing(capacity: other.trace.capacity)
        }
        updateFlags()
    }

    // MARK: Running

    /// Clears the stop, so the machine can run.
    public func resume() {
        stopReason = nil
        machine.stopRequested = false
    }

    /// Starts `command` and returns at once: the machine stops when it's
    /// done, as it runs normally.
    public func begin(_ command: RunCommand) {
        resume()
        arm(command)
    }

    /// Stops the machine at the next instruction. This runs the machine
    /// on to it (a few cycles at most), so it works when nothing else is
    /// running the machine; a CPU that never fetches another instruction
    /// (held in reset, or halted) stops where it is.
    public func pause() {
        guard stopReason == nil else { return }
        arm(.pause)
        var cycles = 0
        while stopReason == nil && cycles < 1000 {
            cycles += max(1, machine.run(cycles: 1000 - cycles))
        }
        if stopReason == nil {
            stop(.requested)
        }
    }

    /// Whether a command from `begin` is still running.
    public var isRunningCommand: Bool { command != nil }

    /// Runs `command` to its end, for at most `maxCycles`: for scripts and
    /// tests (the app uses `begin` and lets the machine run). Returns why
    /// it stopped, or nil if the time ran out.
    @discardableResult
    public func run(_ command: RunCommand, maxCycles: Int) -> StopReason? {
        resume()
        arm(command)
        var remaining = maxCycles
        while stopReason == nil && remaining > 0 {
            let ran = machine.run(cycles: min(remaining, 20_000))
            remaining -= max(ran, 1)
        }
        if stopReason == nil {
            self.command = nil
            updateHooks()
        }
        return stopReason
    }

    private func arm(_ command: RunCommand) {
        self.command = command == .continue ? nil : command
        stepStack = machine.cpu.s
        let pc = machine.instructionAddress
        switch command {
        case .stepOver:
            // JSR: run to the instruction after it, at the same depth.
            if machine.peek(pc) == 0x20 {
                stepTarget = pc &+ 3
            } else {
                self.command = .stepInto
            }
        case .runTo(let address):
            stepTarget = address
        default:
            break
        }
        updateHooks()
    }

    func stop(_ reason: StopReason) {
        guard stopReason == nil else { return }
        stopReason = reason
        stopCount += 1
        machine.stopRequested = true
        // Whatever was running is done.
        if command != nil {
            command = nil
            updateHooks()
        }
    }

    // MARK: Tracing

    /// Starts (or with 0, stops) recording the last `capacity`
    /// instructions.
    public func setTracing(capacity: Int) {
        tracing = capacity > 0
        trace = TraceBuffer(capacity: capacity)
        updateHooks()
    }

    // MARK: Expressions

    /// The OS's entry points, by name, for expressions (`PC == OSWRCH`)
    /// and the disassembly.
    public static let osEntryPoints: [String: UInt16] = [
        "OSCLI": 0xFFF7, "OSBYTE": 0xFFF4, "OSWORD": 0xFFF1, "OSWRCH": 0xFFEE, "OSNEWL": 0xFFE7,
        "OSASCI": 0xFFE3, "OSRDCH": 0xFFE0, "OSFILE": 0xFFDD, "OSARGS": 0xFFDA, "OSBGET": 0xFFD7,
        "OSBPUT": 0xFFD4, "OSGBPB": 0xFFD1, "OSFIND": 0xFFCE, "OSRDRM": 0xFFB9, "OSEVEN": 0xFFBF,
        "GSINIT": 0xFFC2, "GSREAD": 0xFFC5, "NVRDCH": 0xFFC8, "NVWRCH": 0xFFCB,
    ]

    static let osEntryNames: [UInt16: String] = Dictionary(uniqueKeysWithValues: osEntryPoints.map { ($1, $0) })

    /// The OS entry point at `address`, if there is one.
    public static func osEntryName(_ address: UInt16) -> String? {
        osEntryNames[address]
    }

    /// What expressions see: the registers and flags, CYCLES, memory (as
    /// the CPU would read it, without side effects) and the OS's entry
    /// points.
    public var expressionContext: DebugExpression.Context {
        let machine = self.machine
        return DebugExpression.Context(
            register: { machine.register($0) },
            readByte: { machine.peek($0) },
            symbol: { Self.osEntryPoints[$0.uppercased()].map(Int.init) })
    }

    /// Evaluates `text` now (for an address typed in the debugger).
    public func evaluate(_ text: String) throws -> Int {
        try DebugExpression(text).evaluate(expressionContext)
    }

    // MARK: Hooks

    /// A CPU bus access, while `Electron.debugHooks` is set: called once
    /// the access has happened (an opcode is on the data bus).
    @inline(never)
    func accessed(_ address: UInt16, _ access: M6502.BusAccess) {
        if machine.rewinder?.isReplaying == true { return }
        switch access {
        case .opcode:
            executing(address)
        case .write:
            if flags[Int(address)] & Breakpoint.Kind.write.rawValue != 0 {
                check(address, .write)
            }
        case .data, .address:
            if flags[Int(address)] & Breakpoint.Kind.read.rawValue != 0 {
                check(address, .read)
            }
        default:
            break
        }
    }

    /// The instruction at `address` is about to run.
    private func executing(_ address: UInt16) {
        fetches &+= 1
        if tracing { record(address) }
        if flags[Int(address)] & Breakpoint.Kind.execute.rawValue != 0 {
            check(address, .execute)
        }
        guard let command, stopReason == nil else { return }
        let stack = machine.cpu.s
        switch command {
        case .stepInto, .pause:
            stop(command == .pause ? .requested : .stepped)
        case .stepOver:
            if address == stepTarget && stack >= stepStack { stop(.stepped) }
        case .stepOut:
            if stack > stepStack { stop(.stepped) }
        case .runTo:
            if address == stepTarget { stop(.stepped) }
        case .continue:
            break
        }
    }

    private func check(_ address: UInt16, _ kind: Breakpoint.Kind) {
        if kind != .execute, let last = lastDataStop, last.address == address, last.fetch == fetches {
            return
        }
        for index in breakpoints.indices {
            let b = breakpoints[index]
            guard b.enabled, b.kind.contains(kind), b.covers(address) else { continue }
            if let page = b.romPage {
                guard address >= 0x8000 && address < 0xC000 && machine.ula.romPage == page else { continue }
            }
            if let condition = conditions[b.id] {
                guard (try? condition.isTrue(expressionContext)) == true else { continue }
            }
            breakpoints[index].hitCount += 1
            if let target = b.hitTarget, breakpoints[index].hitCount < target { continue }
            if kind != .execute {
                lastDataStop = (address, fetches)
            }
            stop(.breakpoint(id: b.id, address: address, kind: kind))
            return
        }
    }

    private func record(_ address: UInt16) {
        let cpu = machine.cpu
        let length = M6502InstructionInfo.nmos[Int(machine.peek(address))].length
        let bytes = (0..<max(1, length)).map { machine.peek(address &+ UInt16($0)) }
        trace.append(TraceEntry(cycle: machine.cycles, pc: address, a: cpu.a, x: cpu.x, y: cpu.y, s: cpu.s,
                                p: cpu.p, bytes: bytes))
    }
}
