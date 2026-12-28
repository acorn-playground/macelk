// Breakpoints, watchpoints, stepping and tracing for the Electron's 6502.
// (core/src/debug/debugger.rs does it.)
//
// Stops happen on the exact cycle: for an execute breakpoint, the cycle the
// opcode is fetched, so the CPU is about to execute it; for a read or write,
// the cycle of the access, mid-instruction. A stop is sticky: the machine
// won't run again until `resume()` (or a new command).

import CElk
import Foundation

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

/// The last instructions that ran, while tracing.
public struct TraceBuffer {
    let machine: Electron

    public var capacity: Int { elk_debug_trace_capacity(machine.core) }
    public var count: Int { elk_debug_trace_count(machine.core) }

    /// The newest `count` entries, oldest first.
    public func last(_ count: Int) -> [TraceEntry] {
        let count = min(max(0, count), self.count)
        return [elk_trace](unsafeUninitializedCapacity: count) { buffer, used in
            used = elk_debug_trace(machine.core, buffer.baseAddress, count)
        }.map { e in
            TraceEntry(cycle: e.cycle, pc: e.pc, a: e.a, x: e.x, y: e.y, s: e.s, p: e.p,
                       bytes: Array([e.bytes.0, e.bytes.1, e.bytes.2].prefix(Int(e.length))))
        }
    }
}

/// Expressions, in conditions and typed in the debugger: numbers (&1900,
/// 0x1900, %101), registers, flags, CYCLES, the OS's entry points, [&70]
/// for a byte of memory and {&70} for a word, and C's operators.
public enum DebugExpression {
    public struct ParseError: Error, CustomStringConvertible, Equatable {
        public var message: String
        public var description: String { message }
    }

    public struct EvaluationError: Error, CustomStringConvertible, Equatable {
        public var message: String
        public var description: String { message }
    }
}

extension StopReason {
    /// Nil if the machine isn't stopped.
    init?(_ stop: elk_stop) {
        switch stop.kind {
        case 1: self = .breakpoint(id: Int(stop.id), address: stop.address, kind: Breakpoint.Kind(rawValue: stop.access))
        case 2: self = .stepped
        case 3: self = .requested
        default: return nil
        }
    }
}

extension RunCommand {
    /// As the core has it: a number, and an address if it's got one.
    var core: (Int32, UInt16) {
        switch self {
        case .continue: (0, 0)
        case .stepInto: (1, 0)
        case .stepOver: (2, 0)
        case .stepOut: (3, 0)
        case .runTo(let address): (4, address)
        case .pause: (5, 0)
        }
    }
}

/// A machine's debugger.
public struct Debugger {
    let machine: Electron
    private var core: OpaquePointer { machine.core }

    // MARK: Breakpoints

    public var breakpoints: [Breakpoint] { take([Breakpoint].self, elk_debug_breakpoints(core)) }

    /// Adds a breakpoint; returns it with its ID. Throws if its condition
    /// doesn't parse.
    @discardableResult
    public func add(_ breakpoint: Breakpoint) throws(DebugExpression.ParseError) -> Breakpoint {
        let (added, error) = give(breakpoint) { data, length in
            withError { elk_debug_add(core, data, length, $0) }
        }
        guard added.data != nil else { throw DebugExpression.ParseError(message: error) }
        return take(Breakpoint.self, added)
    }

    /// Replaces a breakpoint (the one with the same ID), keeping its hit
    /// count.
    public func update(_ breakpoint: Breakpoint) throws(DebugExpression.ParseError) {
        let (updated, error) = give(breakpoint) { data, length in
            withError { elk_debug_update(core, data, length, $0) }
        }
        if !updated { throw DebugExpression.ParseError(message: error) }
    }

    public func remove(id: Int) {
        elk_debug_remove(core, Int64(id))
    }

    public func removeAllBreakpoints() {
        elk_debug_remove_all(core)
    }

    /// Removes the execute breakpoints at `address`, or adds one if there
    /// are none.
    public func toggleBreakpoint(at address: UInt16) {
        elk_debug_toggle(core, address)
    }

    /// Takes on another machine's breakpoints and tracing (not its stop):
    /// for when this one replaces it.
    public func adopt(_ other: Debugger) {
        elk_debug_adopt(core, other.core)
    }

    // MARK: Running

    public var stopReason: StopReason? { StopReason(elk_debug_stop(core)) }
    /// Counts stops, so two in a row for the same reason can be told apart.
    public var stopCount: Int { Int(elk_debug_stop_count(core)) }
    /// Whether a step (or run to an address) is under way.
    public var isRunningCommand: Bool { elk_debug_is_running_command(core) }

    /// Lets a stopped machine run on.
    public func resume() {
        elk_debug_resume(core)
    }

    /// Starts a command: the machine does it as it's run.
    public func begin(_ command: RunCommand) {
        elk_debug_begin(core, command.core.0, command.core.1)
    }

    /// Stops the machine at the next instruction.
    public func pause() {
        elk_debug_pause(core)
        machine.tellHost()
    }

    /// Does a command, running the machine for at most `maxCycles`. Returns
    /// why it stopped, or nil if it ran out of time.
    @discardableResult
    public func run(_ command: RunCommand, maxCycles: Int) -> StopReason? {
        defer { machine.tellHost() }
        return StopReason(elk_debug_run(core, command.core.0, command.core.1, UInt64(max(0, maxCycles))))
    }

    // MARK: Tracing

    public var trace: TraceBuffer { TraceBuffer(machine: machine) }
    public var tracing: Bool { elk_debug_is_tracing(core) }

    /// Starts (or with 0, stops) recording the last `capacity`
    /// instructions.
    public func setTracing(capacity: Int) {
        elk_debug_set_tracing(core, max(0, capacity))
    }

    // MARK: Expressions

    /// Evaluates `text` now (for an address typed in the debugger).
    public func evaluate(_ text: String) throws(DebugExpression.EvaluationError) -> Int {
        var value: Int64 = 0
        let (evaluated, error) = give(text) { text, length in
            withError { elk_debug_evaluate(core, text, length, &value, $0) }
        }
        if !evaluated { throw DebugExpression.EvaluationError(message: error) }
        return Int(value)
    }

    /// The OS entry point at `address`, if there is one.
    public static func osEntryName(_ address: UInt16) -> String? {
        takeText(elk_os_entry_name(address))
    }
}
