// Slogger's Click: a real-time clock, 32K of battery-backed RAM, and a
// button (the "click") that interrupts whatever's running, for its ROM's
// utilities. After MAME's electron/cart/click.cpp (Nigel Barnes,
// BSD-3-Clause). The ROM is the user's.
//
//     &FCF8 W: the clock's address.  &FCF9 R/W: the clock's data.
//     &FCFC R/W: the page register: b0-1 the ROM's 8K page, shown at
//                &8000-&9FFF; b2-3 the RAM's, at &A000-&BFFF.
//
// It answers in both of the slot's pages. The button holds IRQ while
// pressed.

#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

public final class ClickCartridge: BatteryBackedCartridge {
    public let name = "Click"
    let rom: [UInt8]
    public private(set) var ram: [UInt8]
    var rtc = MC146818(ram: [UInt8](repeating: 0, count: MC146818.ramSize))
    var page: UInt8 = 0
    /// The button, held down.
    public var buttonDown = false

    public var onChange: (([UInt8]) -> Void)?
    var dirty = false
    var ticksSinceSave = 0

    /// `rom`: up to 32K (four 8K pages); `ram`, what the RAM held.
    public init(rom: [UInt8], ram: [UInt8]? = nil) {
        self.rom = Array((rom + [UInt8](repeating: 0xFF, count: 0x8000)).prefix(0x8000))
        if let ram, ram.count == 0x8000 {
            self.ram = ram
        } else {
            self.ram = [UInt8](repeating: 0, count: 0x8000)
        }
        rtc.setTime(Date())
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        switch access.select {
        case .fred:
            switch access.offset {
            case 0xF9: return rtc.read()
            case 0xFC: return page
            default: return nil
            }
        case .rom:
            let offset = access.offset & 0x1FFF
            if access.offset & 0x3FFF < 0x2000 {
                return rom[Int(page & 0x03) << 13 | offset]
            }
            return ram[Int(page >> 2 & 0x03) << 13 | offset]
        default:
            return nil
        }
    }

    public func peek(_ access: CartridgeAccess) -> UInt8? {
        if access.select == .fred { return access.offset == 0xFC ? page : nil }
        return read(access)
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            switch access.offset {
            case 0xF8: rtc.setAddress(value)
            case 0xF9: rtc.setData(value)
            case 0xFC: page = value
            default: break
            }
        case .rom:
            guard access.offset & 0x3FFF >= 0x2000 else { return }
            let index = Int(page >> 2 & 0x03) << 13 | (access.offset & 0x1FFF)
            if ram[index] != value {
                ram[index] = value
                dirty = true
            }
        default:
            break
        }
    }

    public func tick() {
        rtc.update()
        // Saved at most every 50ms, once writes stop for that long.
        guard dirty else { return }
        ticksSinceSave += 1
        if ticksSinceSave >= 50_000 {
            ticksSinceSave = 0
            dirty = false
            onChange?(ram)
        }
    }

    public var irq: Bool { buttonDown }

    public func reset(powerOn: Bool) {
        page = 0
    }

    public struct State: Codable, Sendable {
        var ram: Data
        var rtc: MC146818
        var page: UInt8
    }

    public var savedState: DeviceState { .click(State(ram: Data(ram), rtc: rtc, page: page)) }

    public func restore(_ state: DeviceState) {
        guard case .click(let s) = state else { return }
        if s.ram.count == ram.count { ram = [UInt8](s.ram) }
        rtc = s.rtc
        page = s.page
    }
}
