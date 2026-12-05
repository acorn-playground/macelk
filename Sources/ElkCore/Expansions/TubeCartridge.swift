#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

// Acorn's Tube interface cartridge, with a 6502 Second Processor on its
// Tube: the cartridge's Tube ULA answers at &FCE0-&FCEF (the BBC Micro's
// &FEE0-&FEE7, twice), and its 8K ROM, the Electron's Tube host code (Acorn's
// Tube host 1.21, elk-tube-1.21.rom, which isn't bundled), is in page 13.
// As MAME's electron/cart/tube.cpp (Nigel Barnes, BSD-3-Clause).
//
// The Second Processor is MacBeeb's (after b2's): a 3MHz 65C02 with 64K,
// booting from its Tube OS ROM (Tube 1.10).

/// The 6502 Second Processor: a 3MHz 65C02 with 64K of RAM. At power on and
/// reset it's in boot mode, where reads of &F000-&FFFF come from its ROM
/// (writes still go to RAM), until it first touches the Tube's registers at
/// &FEF0-&FEF7. (MacBeeb's SecondProcessor, after b2's.)
public final class SecondProcessor {
    enum IRQDevice {
        static let tube: UInt8 = 1 << 0
    }

    public let cpu = M6502(variant: .rockwell)
    var ram: [UInt8]
    /// 4K; the 2K ROM at the top (&F800-&FFFF).
    let rom: [UInt8]
    public internal(set) var bootMode = true

    init(rom romImage: [UInt8]) {
        let image = Array(romImage.prefix(4096))
        rom = [UInt8](repeating: 0, count: 4096 - image.count) + image
        ram = [UInt8](repeating: 0, count: 0x10000)
        cpu.reset()
    }

    public func peek(_ address: UInt16) -> UInt8 {
        bootMode && address >= 0xF000 ? rom[Int(address & 0xFFF)] : ram[Int(address)]
    }

    func reset() {
        cpu.reset()
        bootMode = true
    }

    /// Runs one parasite cycle.
    @inline(__always)
    func step(tube: inout Tube) {
        cpu.tick()
        if tube.tubeResetRequested {
            tube.reset()
        }
        if tube.parasiteResetRequested {
            reset()
        }
        cpu.setIRQ(IRQDevice.tube, tube.parasiteIRQ)
        cpu.setNMI(IRQDevice.tube, tube.parasiteNMI)

        let address = cpu.abus
        if address & 0xFFF0 == 0xFEF0 {
            if cpu.access == .write {
                tube.parasiteWrite(Int(address), cpu.dbus)
            } else {
                cpu.dbus = tube.parasiteRead(Int(address))
            }
            bootMode = false
        } else if cpu.access == .write {
            ram[Int(address)] = cpu.dbus
        } else if bootMode && address >= 0xF000 {
            cpu.dbus = rom[Int(address & 0xFFF)]
        } else {
            cpu.dbus = ram[Int(address)]
        }
    }
}

public final class TubeCartridge: Cartridge {
    public let name = "Tube Interface"
    /// The Tube host code, 8K, in page 13 (an empty socket reads &FF).
    let hostROM: [UInt8]
    public internal(set) var tube = Tube()
    public let parasite: SecondProcessor

    /// `hostROM`: the Electron Tube host ROM; `clientROM`: the Second
    /// Processor's (Tube 1.10, 2K).
    public init(hostROM: [UInt8]?, clientROM: [UInt8]) {
        if let hostROM, !hostROM.isEmpty {
            let image = Array(hostROM.prefix(0x2000))
            self.hostROM = image + [UInt8](repeating: 0xFF, count: 0x2000 - image.count)
        } else {
            self.hostROM = [UInt8](repeating: 0xFF, count: 0x2000)
        }
        parasite = SecondProcessor(rom: clientROM)
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        switch access.select {
        case .fred where (0xE0..<0xF0).contains(access.offset & 0xFF):
            return tube.hostRead(access.offset & 7)
        case .page13:
            return hostROM[access.offset & 0x1FFF]
        default:
            return nil
        }
    }

    public func peek(_ access: CartridgeAccess) -> UInt8? {
        switch access.select {
        case .fred where (0xE0..<0xF0).contains(access.offset & 0xFF):
            return tube.hostPeek(access.offset & 7)
        case .page13:
            return hostROM[access.offset & 0x1FFF]
        default:
            return nil
        }
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        if access.select == .fred && (0xE0..<0xF0).contains(access.offset & 0xFF) {
            tube.hostWrite(access.offset & 7, value)
        }
    }

    /// A microsecond: three of the Second Processor's cycles.
    public func tick() {
        parasite.step(tube: &tube)
        parasite.step(tube: &tube)
        parasite.step(tube: &tube)
    }

    public var irq: Bool { tube.hostIRQ }

    public func reset(powerOn: Bool) {
        tube.reset()
        parasite.reset()
        if powerOn {
            parasite.ram = [UInt8](repeating: 0, count: 0x10000)
        }
    }

    public struct State: Codable, Sendable {
        var tube: Tube
        var cpu: M6502.Snapshot
        var ram: Data
        var bootMode: Bool
    }

    public var savedState: DeviceState {
        .tube(State(tube: tube, cpu: parasite.cpu.snapshot, ram: Data(parasite.ram), bootMode: parasite.bootMode))
    }

    public func restore(_ state: DeviceState) {
        guard case .tube(let s) = state, s.ram.count == 0x10000 else { return }
        tube = s.tube
        parasite.cpu.restore(s.cpu)
        parasite.ram = [UInt8](s.ram)
        parasite.bootMode = s.bootMode
    }
}
