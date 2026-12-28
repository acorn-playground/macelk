import CElk

/// A machine's 6502: its registers, as they are now. (The debugger's
/// `setRegister` changes them.)
public struct M6502 {
    let machine: Electron
    private var state: elk_cpu { elk_machine_cpu(machine.core) }

    public enum Variant: Int32, Sendable, CaseIterable {
        /// NMOS 6502 with undocumented instructions (the Electron's).
        case nmos
        /// CMOS 65C02/65SC12 without the Rockwell bit instructions.
        case cmos
        /// Rockwell 65C02 (6502 Second Processor).
        case rockwell
    }

    public var a: UInt8 { state.a }
    public var x: UInt8 { state.x }
    public var y: UInt8 { state.y }
    public var s: UInt8 { state.s }
    public var p: UInt8 { state.p }
    public var pc: UInt16 { state.pc }
    /// Address of the pending bus access.
    public var abus: UInt16 { state.abus }
    /// The pending bus access is an opcode fetch: the CPU is about to
    /// execute the instruction at `abus`.
    public var isAboutToExecute: Bool { state.about_to_execute }

    /// Stops it for good (until it's reset).
    public func halt() {
        elk_machine_halt_cpu(machine.core)
    }
}

public struct M6502Disassembler: Sendable {
    let variant: M6502.Variant

    public init(variant: M6502.Variant) {
        self.variant = variant
    }

    /// Disassembles the instruction at `address`, reading memory with
    /// `read`. Returns its text and its length in bytes.
    public func disassemble(at address: UInt16, read: (UInt16) -> UInt8) -> (text: String, length: Int) {
        var length: Int32 = 0
        let text = takeText(elk_disassemble(variant.rawValue, address, read(address), read(address &+ 1), read(address &+ 2),
                                            &length))
        return (text ?? "", Int(length))
    }
}
