// Everything a debugger window shows, gathered on the emulation thread in
// one go and handed to the user interface as a value. (After MacBeeb's.)

/// What a debugger front end wants to see.
public struct DebugView: Sendable, Equatable {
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

    public struct Register: Sendable, Equatable, Identifiable {
        public var name: String
        public var value: Int
        /// Hex digits to show.
        public var digits: Int
        public var id: String { name }
    }

    public struct Flag: Sendable, Equatable, Identifiable {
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

    public struct StackEntry: Sendable, Equatable, Identifiable {
        public var address: UInt16
        public var value: UInt8
        public var id: UInt16 { address }
    }

    public init(machine m: Electron, view: DebugView) {
        self.view = view
        let debugger = m.debugger
        stopReason = debugger.stopReason
        stopCount = debugger.stopCount
        isRunningCommand = debugger.isRunningCommand
        cycles = m.cycles
        let cpu = m.cpu
        let pc = m.instructionAddress
        self.pc = pc
        atInstruction = m.isAtInstruction
        registers = [
            Register(name: "A", value: Int(cpu.a), digits: 2),
            Register(name: "X", value: Int(cpu.x), digits: 2),
            Register(name: "Y", value: Int(cpu.y), digits: 2),
            Register(name: "S", value: Int(cpu.s), digits: 2),
            Register(name: "P", value: Int(cpu.p), digits: 2),
            Register(name: "PC", value: Int(pc), digits: 4),
        ]
        flags = [("N", cpu.n), ("V", cpu.v), ("D", cpu.d), ("I", cpu.i), ("Z", cpu.z), ("C", cpu.c)]
            .map { Flag(name: $0.0, set: $0.1) }
        romPage = m.ula.romPage
        romPageName = m.romPageName(m.ula.romPage)

        let read = { (a: UInt16) in m.peek(a) }
        let disassembler = M6502Disassembler(variant: .nmos)
        // Instructions known to have run are reliable places to start.
        let known = Set(debugger.tracing ? debugger.trace.last(256).map(\.pc) : [])
        let start = view.disassemblyStart ?? Self.start(before: pc, known: known, disassembler: disassembler, read: read)
        let executeBreakpoints = debugger.breakpoints.filter { $0.kind.contains(.execute) && $0.start == $0.end }
        var address = start
        var lines: [Line] = []
        for _ in 0..<view.disassemblyLines {
            let (text, length) = disassembler.disassemble(at: address, read: read)
            let bytes = (0..<length).map { read(address &+ UInt16($0)) }
            var comment: String?
            if bytes.count == 3, [0x20, 0x4C].contains(bytes[0]) {
                comment = Debugger.osEntryName(UInt16(bytes[2]) << 8 | UInt16(bytes[1]))
            }
            let here = executeBreakpoints.filter { $0.start == address }
            lines.append(Line(address: address, bytes: bytes, text: text, comment: comment, isPC: address == pc,
                              breakpoints: here.map(\.id), breakpointEnabled: here.contains { $0.enabled }))
            let next = address &+ UInt16(length)
            if next < address { break }
            address = next
        }
        disassembly = lines

        memory = (0..<view.memoryLength).map { m.peek(view.memoryAddress &+ UInt16(truncatingIfNeeded: $0)) }
        stack = m.stackContents.map { StackEntry(address: $0.address, value: $0.value) }
        breakpoints = debugger.breakpoints
        hardware = m.hardwareState
        tracing = debugger.tracing
        if tracing {
            trace = debugger.trace.last(view.traceCount).enumerated().map { index, entry in
                let text = disassembler.disassemble(at: entry.pc) { a in
                    let offset = Int(a &- entry.pc)
                    return offset < entry.bytes.count ? entry.bytes[offset] : 0
                }.text
                return TraceLine(index: index, entry: entry, text: text)
            }
        } else {
            trace = []
        }
    }

    /// A disassembly start a few instructions before `pc` that lands on
    /// it: preferably one in `known` (addresses instructions ran from).
    static func start(before pc: UInt16, known: Set<UInt16> = [], disassembler: M6502Disassembler,
                      read: (UInt16) -> UInt8) -> UInt16 {
        /// How many instructions from `start` reach `pc` exactly, if any.
        func lands(from start: UInt16) -> Int? {
            var address = start
            var count = 0
            while address != pc && count < 30 {
                let next = address &+ UInt16(disassembler.disassemble(at: address, read: read).length)
                // Stepped over the PC: this start is out of step.
                if next > pc && address < pc { return nil }
                address = next
                count += 1
            }
            return address == pc ? count : nil
        }
        for back in stride(from: 24, through: 1, by: -1) where known.contains(pc &- UInt16(back)) {
            if lands(from: pc &- UInt16(back)) != nil {
                return pc &- UInt16(back)
            }
        }
        for back in stride(from: 24, through: 1, by: -1) {
            if let count = lands(from: pc &- UInt16(back)), count >= 4 {
                return pc &- UInt16(back)
            }
        }
        return pc
    }
}
