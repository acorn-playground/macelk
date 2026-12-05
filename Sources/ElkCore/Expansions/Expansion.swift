#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

// The expansion bus: what plugs into the Electron's expansion port (the
// Plus 1, the Plus 3 and others), and the cartridges that plug into a
// Plus 1's slots.
//
// As in MAME's electron/exp.h (Nigel Barnes, BSD-3-Clause), every device
// sees the accesses it might decode, and several can answer a read: their
// answers are ANDed, as on the open collector bus. A read nobody answers
// leaves the data bus as it was (the last byte the CPU fetched), as on a
// real Electron.
//
// Devices see: paged ROM (&8000-&BFFF) while an external page is selected
// (0-7 or 12-15: the ULA keeps 8-11 for the keyboard and BASIC), with the
// page; FRED (&FCxx) and JIM (&FDxx).

/// Something plugged into the expansion port.
public protocol Expansion: AnyObject {
    /// A read: nil leaves the bus alone. `page` is the paged ROM selected.
    func read(_ address: UInt16, page: UInt8) -> UInt8?
    /// A read for the debugger: no side effects.
    func peek(_ address: UInt16, page: UInt8) -> UInt8?
    func write(_ address: UInt16, _ value: UInt8, page: UInt8)
    /// A microsecond has passed (1MHz, every other machine cycle).
    func tick()
    var irq: Bool { get }
    var nmi: Bool { get }
    /// The reset line: BREAK, or power on.
    func reset(powerOn: Bool)
    /// What it adds to the sound, sampled at 250kHz (0 to 1 is full scale).
    func soundLevel() -> Float
    /// Everything that changes as it runs, for save states and rewind.
    var savedState: DeviceState { get }
    /// Restores what `savedState` gave (from the same kind of device).
    func restore(_ state: DeviceState)
}

extension Expansion {
    public var savedState: DeviceState { .none }
    public func restore(_ state: DeviceState) {}
    public func peek(_ address: UInt16, page: UInt8) -> UInt8? { nil }
    public func tick() {}
    public var irq: Bool { false }
    public var nmi: Bool { false }
    public func reset(powerOn: Bool) {}
    public func soundLevel() -> Float { 0 }
}

/// How a cartridge is being addressed, as the slot's lines say (MAME's
/// infc, infd, romqa, oe and oe2).
public struct CartridgeAccess: Sendable, Equatable {
    public enum Select: Sendable, Equatable {
        /// The slot's own ROM pages (0 and 1 for the Plus 1's rear slot,
        /// 2 and 3 for the front): `qa` is the page's low bit.
        case rom(qa: Bool)
        /// Page 13, shared by both slots (OE2).
        case page13
        /// FRED, &FC00-&FCFF.
        case fred
        /// JIM, &FD00-&FDFF.
        case jim
    }

    public var select: Select
    /// The offset: 14 bits in a ROM page, 8 in FRED or JIM.
    public var offset: Int

    public init(_ select: Select, offset: Int) {
        self.select = select
        self.offset = offset
    }
}

/// Something in a cartridge slot.
public protocol Cartridge: AnyObject {
    var name: String { get }
    func read(_ access: CartridgeAccess) -> UInt8?
    func peek(_ access: CartridgeAccess) -> UInt8?
    func write(_ access: CartridgeAccess, _ value: UInt8)
    func tick()
    var irq: Bool { get }
    var nmi: Bool { get }
    func reset(powerOn: Bool)
    func soundLevel() -> Float
    var savedState: DeviceState { get }
    func restore(_ state: DeviceState)
}

extension Cartridge {
    public var savedState: DeviceState { .none }
    public func restore(_ state: DeviceState) {}
    public func peek(_ access: CartridgeAccess) -> UInt8? {
        if case .rom = access.select { return read(access) }
        if access.select == .page13 { return read(access) }
        return nil
    }
    public func write(_ access: CartridgeAccess, _ value: UInt8) {}
    public func tick() {}
    public var irq: Bool { false }
    public var nmi: Bool { false }
    public func reset(powerOn: Bool) {}
    public func soundLevel() -> Float { 0 }
}

// MARK: Cartridges

/// A plain ROM cartridge: one or two 16K ROMs, in the slot's two pages (an
/// 8K ROM appears twice in its page). Some games came as two ROMs, a "lower"
/// for the even page and an "upper" for the odd.
public final class ROMCartridge: Cartridge {
    public let name: String
    let lower: [UInt8]
    let upper: [UInt8]

    /// `image`: 8K or 16K (in both pages, as MAME treats a single ROM), or
    /// 32K (lower then upper).
    public init(name: String, image: [UInt8]) {
        self.name = name
        let padded = Self.pad(image)
        if padded.count >= 0x8000 {
            lower = Array(padded[0..<0x4000])
            upper = Array(padded[0x4000..<0x8000])
        } else {
            lower = padded
            upper = padded
        }
    }

    public init(name: String, lower: [UInt8]?, upper: [UInt8]?) {
        self.name = name
        self.lower = lower.map(Self.pad) ?? [UInt8](repeating: 0xFF, count: 0x4000)
        self.upper = upper.map(Self.pad) ?? [UInt8](repeating: 0xFF, count: 0x4000)
    }

    /// Pads or mirrors to 16K (or 32K).
    static func pad(_ image: [UInt8]) -> [UInt8] {
        if image.count >= 0x8000 { return Array(image.prefix(0x8000)) }
        if image.count > 0x2000 {
            return image + [UInt8](repeating: 0xFF, count: max(0, 0x4000 - image.count))
        }
        // 8K or less: mirrored.
        let half = image + [UInt8](repeating: 0xFF, count: 0x2000 - image.count)
        return half + half
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        guard case .rom(let qa) = access.select else { return nil }
        return (qa ? upper : lower)[access.offset & 0x3FFF]
    }
}

/// The Complex Software Systems Sound Expansion (version 3): an SN76489 at
/// 4MHz written through &FC98 (the byte) and &FC99 (bit 0's rising edge
/// writes it), and its ROM (8K) and 8K of RAM in page 13. As MAME's sndexp3
/// (Nigel Barnes, BSD-3-Clause).
public final class SoundExpansion: Cartridge {
    public let name = "Sound Expansion"
    let rom: [UInt8]
    var ram = [UInt8](repeating: 0, count: 0x2000)
    var chip = SN76489(tone: false)
    var latch: UInt8 = 0
    var strobe = false
    var pendingWrite = false
    var phase = 0
    var output = SN76489.Output.zero

    public init(rom: [UInt8]) {
        self.rom = Array((rom + [UInt8](repeating: 0xFF, count: 0x2000)).prefix(0x2000))
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        guard access.select == .page13 else { return nil }
        let offset = access.offset & 0x3FFF
        return offset < 0x2000 ? rom[offset] : ram[offset & 0x1FFF]
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            switch access.offset & 0xFF {
            case 0x98:
                latch = value
            case 0x99:
                if value & 1 != 0 && !strobe { pendingWrite = true }
                strobe = value & 1 != 0
            default:
                break
            }
        case .page13:
            let offset = access.offset & 0x3FFF
            if offset >= 0x2000 { ram[offset & 0x1FFF] = value }
        default:
            break
        }
    }

    /// The chip runs at 250kHz (4MHz / 16): every 4 microseconds.
    public func tick() {
        phase += 1
        if phase == 4 {
            phase = 0
            output = chip.update(write: pendingWrite, value: latch)
            pendingWrite = false
        }
    }

    public func reset(powerOn: Bool) {
        if powerOn {
            chip = SN76489(tone: false)
            ram = [UInt8](repeating: 0, count: 0x2000)
        }
    }

    public func soundLevel() -> Float { SoundMixer.level(output) }

    public struct State: Codable, Sendable {
        var ram: Data
        var chip: SN76489
        var latch: UInt8
        var strobe: Bool
        var pendingWrite: Bool
        var phase: Int
        var output: SN76489.Output
    }

    public var savedState: DeviceState {
        .soundExpansion(State(ram: Data(ram), chip: chip, latch: latch, strobe: strobe, pendingWrite: pendingWrite,
                              phase: phase, output: output))
    }

    public func restore(_ state: DeviceState) {
        guard case .soundExpansion(let s) = state else { return }
        ram = [UInt8](s.ram.prefix(0x2000)) + [UInt8](repeating: 0, count: max(0, 0x2000 - s.ram.count))
        chip = s.chip
        latch = s.latch
        strobe = s.strobe
        pendingWrite = s.pendingWrite
        phase = s.phase
        output = s.output
    }
}
