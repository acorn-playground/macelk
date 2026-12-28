// The machine's side of the debugger: registers by name, the stack, and
// the hardware's state as labelled rows.

import CElk

extension Electron {
    /// The debugger, created on first use.
    public var debugger: Debugger {
        elk_debug_create(core)
        return Debugger(machine: self)
    }

    /// The debugger, if it's been used (see `debugger`).
    public var debuggerIfCreated: Debugger? {
        elk_debug_exists(core) ? Debugger(machine: self) : nil
    }

    /// Whether the debugger has stopped the machine (`run` does nothing
    /// until it's resumed).
    public var isStoppedByDebugger: Bool { elk_debug_is_stopped(core) }

    /// Whether the debugger wants to see every bus access.
    var debugHooks: Bool { elk_debug_is_watching(core) }

    /// The address of the instruction the CPU is about to execute or is in
    /// the middle of.
    public var instructionAddress: UInt16 { elk_debug_instruction_address(core) }

    /// Whether the CPU is between instructions (it is at every stop but a
    /// watchpoint's).
    public var isAtInstruction: Bool { cpu.isAboutToExecute }

    /// A register or flag by name (A X Y S P PC, C Z I D V N), or CYCLES.
    public func register(_ name: String) -> Int? {
        var value: Int64 = 0
        return give(name) { elk_debug_register(core, $0, $1, &value) } ? Int(value) : nil
    }

    public struct RegisterError: Error, CustomStringConvertible {
        public var description: String
    }

    /// Sets a register or flag by name. PC can only be set between
    /// instructions.
    public func setRegister(_ name: String, to value: Int) throws(RegisterError) {
        let (set, error) = give(name) { name, length in
            withError { elk_debug_set_register(core, name, length, Int64(value), $0) }
        }
        if !set { throw RegisterError(description: error) }
    }

    /// What's on the stack, top first: from S+1 up to &1FF.
    public var stackContents: [(address: UInt16, value: UInt8)] {
        var first: UInt16 = 0
        let bytes = take(elk_debug_stack(core, &first)) ?? []
        return bytes.enumerated().map { (first + UInt16($0.offset), $0.element) }
    }

    /// Every device's state.
    public var hardwareState: [HardwareSection] { take([HardwareSection].self, elk_debug_hardware(core)) }

    /// What's in a paged ROM page.
    public func romPageName(_ page: UInt8) -> String {
        takeText(elk_debug_rom_page_name(core, page)) ?? ""
    }
}

/// A device's state as labelled rows, for the debugger.
public struct HardwareSection: Sendable, Equatable, Identifiable, Decodable {
    public struct Row: Sendable, Equatable, Identifiable, Decodable {
        public var label: String
        public var value: String
        public var id: String { label }
    }

    public var name: String
    public var rows: [Row]
    public var id: String { name }
}
