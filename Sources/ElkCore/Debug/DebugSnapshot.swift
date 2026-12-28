// Everything a debugger window shows, gathered on the emulation thread in
// one go and handed to the user interface as a value. (After MacBeeb's; core/
// src/debug/debug_snapshot.rs gathers it.)

import CElk
import Foundation

/// What a debugger front end wants to see.
public struct DebugView: Sendable, Equatable, Encodable {
    /// Where the disassembly starts; nil follows the PC.
    public var disassemblyStart: UInt16?
    public var disassemblyLines = 64
    public var memoryAddress: UInt16 = 0
    public var memoryLength = 512
    public var traceCount = 200

    public init() {}
}

public struct DebugSnapshot: Sendable {
    public struct Line: Sendable, Equatable, Identifiable {
        public var address: UInt16
        public var bytes: [UInt8]
        public var text: String
        /// The OS entry point a JSR or JMP goes to, if it's one.
        public var comment: String?
        public var isPC: Bool
        /// The execute breakpoints set here (enabled or not).
        public var breakpoints: [Int]
        public var breakpointEnabled: Bool
        public var id: UInt16 { address }
    }

    public struct Register: Sendable, Equatable, Identifiable, Decodable {
        public var name: String
        public var value: Int
        /// Hex digits to show.
        public var digits: Int
        public var id: String { name }
    }

    public struct Flag: Sendable, Equatable, Identifiable, Decodable {
        public var name: String
        public var set: Bool
        public var id: String { name }
    }

    public struct TraceLine: Sendable, Equatable, Identifiable {
        public var index: Int
        public var entry: TraceEntry
        public var text: String
        public var id: Int { index }
    }

    public var view: DebugView
    public var stopReason: StopReason?
    public var stopCount: Int
    public var isRunningCommand: Bool
    public var cycles: UInt64
    public var pc: UInt16
    public var atInstruction: Bool
    public var registers: [Register]
    public var flags: [Flag]
    public var romPage: UInt8
    public var romPageName: String
    public var disassembly: [Line]
    public var memory: [UInt8]
    /// The stack from S+1 up to &1FF (at most 48 bytes).
    public var stack: [StackEntry]
    public var breakpoints: [Breakpoint]
    public var hardware: [HardwareSection]
    public var tracing: Bool
    public var trace: [TraceLine]

    public struct StackEntry: Sendable, Equatable, Identifiable, Decodable {
        public var address: UInt16
        public var value: UInt8
        public var id: UInt16 { address }
    }

    public init(machine: Electron, view: DebugView) {
        self.view = view
        let debugger = machine.debugger
        stopReason = debugger.stopReason
        stopCount = debugger.stopCount
        isRunningCommand = debugger.isRunningCommand
        let s = take(FromCore.self, give(view) { elk_debug_snapshot(machine.core, $0, $1) })
        cycles = s.cycles
        pc = s.pc
        atInstruction = s.atInstruction
        registers = s.registers
        flags = s.flags
        romPage = s.romPage
        romPageName = s.romPageName
        disassembly = s.disassembly.map {
            Line(address: $0.address, bytes: [UInt8]($0.bytes), text: $0.text, comment: $0.comment, isPC: $0.isPC,
                 breakpoints: $0.breakpoints, breakpointEnabled: $0.breakpointEnabled)
        }
        memory = [UInt8](s.memory)
        stack = s.stack
        breakpoints = s.breakpoints
        hardware = s.hardware
        tracing = s.tracing
        trace = s.trace.map {
            let e = $0.entry
            return TraceLine(index: $0.index, entry: TraceEntry(cycle: e.cycle, pc: e.pc, a: e.a, x: e.x, y: e.y, s: e.s, p: e.p,
                                                               bytes: [UInt8](e.bytes)), text: $0.text)
        }
    }

    /// What the core gives, with bytes as data.
    private struct FromCore: Decodable {
        struct Line: Decodable {
            var address: UInt16
            var bytes: Data
            var text: String
            var comment: String?
            var isPC: Bool
            var breakpoints: [Int]
            var breakpointEnabled: Bool
        }

        struct TraceLine: Decodable {
            struct Entry: Decodable {
                var cycle: UInt64
                var pc: UInt16
                var a, x, y, s, p: UInt8
                var bytes: Data
            }
            var index: Int
            var entry: Entry
            var text: String
        }

        var cycles: UInt64
        var pc: UInt16
        var atInstruction: Bool
        var registers: [Register]
        var flags: [Flag]
        var romPage: UInt8
        var romPageName: String
        var disassembly: [Line]
        var memory: Data
        var stack: [StackEntry]
        var breakpoints: [Breakpoint]
        var hardware: [HardwareSection]
        var tracing: Bool
        var trace: [TraceLine]
    }
}
