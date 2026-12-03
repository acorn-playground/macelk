// The ElkSD-Plus 1 (RAMTOP Retro): an SD card on an SPI port, for MMFS,
// with 32K of RAM. After MAME's electron/cart/elksdp1.cpp (Nigel Barnes,
// BSD-3-Clause). The ROM (MMFS, built for it) and the card are the user's.
//
//     &FC80 R: the byte received. W: a byte to send (8 clocks).
//     &FC81 R: b0 set while sending. W: b0 set, the fast clock (8MHz; else
//              500kHz).
//
// RAM fills the odd page and &B600-&BFFF of the even (the ROM's below).

public final class ElkSDCartridge: Cartridge {
    public let name = "ElkSD-Plus 1"
    let rom: [UInt8]
    var ram = [UInt8](repeating: 0, count: 0x8000)
    public let card: SDCard
    var inLatch: UInt8 = 0xFF
    var pending: UInt8?
    /// 1MHz ticks till the byte's sent.
    var busy = 0
    var fastClock = false

    public init(rom: [UInt8], storage: SDCardStorage?) {
        self.rom = Array((rom + [UInt8](repeating: 0xFF, count: 0x4000)).prefix(0x4000))
        card = SDCard(storage: storage)
    }

    @inline(__always)
    func ramIndex(_ qa: Bool, _ offset: Int) -> Int? {
        let offset = offset & 0x3FFF
        guard qa || offset >= 0x3600 else { return nil }
        return offset | (qa ? 0x4000 : 0)
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        switch access.select {
        case .fred:
            switch access.offset {
            case 0x80: return inLatch
            case 0x81: return busy > 0 ? 0x01 : 0x00
            default: return nil
            }
        case .rom(let qa):
            if let i = ramIndex(qa, access.offset) { return ram[i] }
            return rom[access.offset & 0x3FFF]
        default:
            return nil
        }
    }

    public func peek(_ access: CartridgeAccess) -> UInt8? { read(access) }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            switch access.offset {
            case 0x80:
                pending = value
                // 16 half-clocks: 2us at 8MHz, 32us at 500kHz.
                busy = fastClock ? 2 : 32
            case 0x81:
                fastClock = value & 1 != 0
            default:
                break
            }
        case .rom(let qa):
            if let i = ramIndex(qa, access.offset) { ram[i] = value }
        default:
            break
        }
    }

    public func tick() {
        guard busy > 0 else { return }
        busy -= 1
        if busy == 0, let byte = pending {
            pending = nil
            inLatch = card.exchange(byte)
        }
    }

    public func reset(powerOn: Bool) {
        busy = 0
        pending = nil
        if powerOn {
            ram = [UInt8](repeating: 0, count: 0x8000)
            card.restore(SDCard.State(idle: true))
        }
    }

    public struct State: Codable, Sendable {
        var ram: [UInt8]
        var inLatch: UInt8
        var pending: UInt8?
        var busy: Int
        var fastClock: Bool
        var card: SDCard.State
    }

    public var savedState: DeviceState {
        .elkSD(State(ram: ram, inLatch: inLatch, pending: pending, busy: busy, fastClock: fastClock, card: card.state))
    }

    public func restore(_ state: DeviceState) {
        guard case .elkSD(let s) = state else { return }
        if s.ram.count == ram.count { ram = s.ram }
        inLatch = s.inLatch
        pending = s.pending
        busy = s.busy
        fastClock = s.fastClock
        card.restore(s.card)
    }
}
