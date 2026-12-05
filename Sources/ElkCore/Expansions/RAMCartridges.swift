#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

// Sideways RAM cartridges for the Plus 1's slots, as MAME's electron/cart
// abr.cpp and aqr.cpp (Nigel Barnes, BSD-3-Clause). With their utilities (or
// anything that writes to &8000-&BFFF with the page selected) they take ROM
// images, which the OS finds after BREAK.

/// Advanced Computer Products' Advanced Battery-backed RAM: 32K, the slot's
/// two pages, each write-protected by writing to &FCDD (lower) or &FCDF
/// (upper), and unprotected by &FCDC or &FCDE. Its battery keeps what's in
/// it: `onChange` gets the contents after a write, at most every frame or
/// so, to keep them.
/// A cartridge whose RAM is kept while the machine's off: `onChange` gets
/// its contents when they've changed.
public protocol BatteryBackedCartridge: Cartridge {
    var onChange: (([UInt8]) -> Void)? { get set }
}

public final class BatteryBackedRAMCartridge: BatteryBackedCartridge {
    public let name = "Advanced Battery-backed RAM"
    public private(set) var ram: [UInt8]
    var locked = (false, false)
    /// Called (on the emulation thread) when the RAM has changed.
    public var onChange: (([UInt8]) -> Void)?
    var dirty = false
    var ticksSinceSave = 0

    public init(contents: [UInt8]? = nil) {
        if let contents, contents.count == 0x8000 {
            ram = contents
        } else {
            ram = [UInt8](repeating: 0xFF, count: 0x8000)
        }
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        guard case .rom(let qa) = access.select else { return nil }
        return ram[access.offset & 0x3FFF | (qa ? 0x4000 : 0)]
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            switch access.offset & 0xFF {
            case 0xDC: locked.0 = false
            case 0xDD: locked.0 = true
            case 0xDE: locked.1 = false
            case 0xDF: locked.1 = true
            default: break
            }
        case .rom(let qa):
            guard !(qa ? locked.1 : locked.0) else { return }
            let index = access.offset & 0x3FFF | (qa ? 0x4000 : 0)
            if ram[index] != value {
                ram[index] = value
                dirty = true
            }
        default:
            break
        }
    }

    public func tick() {
        // Saved at most every 50ms, once writes stop for that long.
        guard dirty else { return }
        ticksSinceSave += 1
        if ticksSinceSave >= 50_000 {
            ticksSinceSave = 0
            dirty = false
            onChange?(ram)
        }
    }

    public struct State: Codable, Sendable {
        var ram: Data
        var locked0: Bool
        var locked1: Bool
    }

    public var savedState: DeviceState {
        .batteryBackedRAM(State(ram: Data(ram), locked0: locked.0, locked1: locked.1))
    }

    public func restore(_ state: DeviceState) {
        guard case .batteryBackedRAM(let s) = state, s.ram.count == 0x8000 else { return }
        ram = [UInt8](s.ram)
        locked = (s.locked0, s.locked1)
    }
}

/// Advanced Computer Products' Advanced Quarter Meg RAM: 256K in sixteen
/// 16K banks, the one chosen by writing to &FCFC seen in both the slot's
/// pages. (&FCFD and &FCFE set and clear a lock MAME doesn't act on;
/// nor does this.)
public final class QuarterMegRAMCartridge: Cartridge {
    public let name = "Advanced Quarter Meg RAM"
    var ram = [UInt8](repeating: 0, count: 0x40000)
    var bank: UInt8 = 0
    var lock = false

    public init() {}

    public func read(_ access: CartridgeAccess) -> UInt8? {
        guard case .rom = access.select else { return nil }
        return ram[access.offset & 0x3FFF | Int(bank & 0x0F) << 14]
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            switch access.offset & 0xFF {
            case 0xFC: bank = value
            case 0xFD: lock = false
            case 0xFE: lock = true
            default: break
            }
        case .rom:
            ram[access.offset & 0x3FFF | Int(bank & 0x0F) << 14] = value
        default:
            break
        }
    }

    public func reset(powerOn: Bool) {
        if powerOn { bank = 0 }
    }

    public struct State: Codable, Sendable {
        var ram: Data
        var bank: UInt8
        var lock: Bool
    }

    public var savedState: DeviceState {
        .quarterMegRAM(State(ram: Data(ram), bank: bank, lock: lock))
    }

    public func restore(_ state: DeviceState) {
        guard case .quarterMegRAM(let s) = state, s.ram.count == 0x40000 else { return }
        ram = [UInt8](s.ram)
        bank = s.bank
        lock = s.lock
    }
}
