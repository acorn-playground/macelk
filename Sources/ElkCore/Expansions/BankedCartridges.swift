// Cartridges that page a big ROM (or flash) through the slot's pages. After
// MAME's electron/cart/mgc.cpp and sp64.cpp (Nigel Barnes, BSD-3-Clause).

/// The Mega Games Cartridge: 4MB of flash holding dozens of games, paged
/// 16K at a time (needs a Plus 1 or a Rombox Plus). The user supplies the
/// image.
///
///     &FC00 W: the page (b0-b6).
///     &FC08 W: control: b2 set, b1 chooses the half for both of the
///              slot's pages; b2 clear, the even page shows the upper half
///              and the odd page the lower.
///
/// Writes to the pages write the flash (the menu keeps its settings there).
public final class MegaGamesCartridge: Cartridge {
    public let name = "Mega Games Cartridge"
    var flash: [UInt8]
    var pageLatch: UInt8 = 0
    var controlLatch: UInt8 = 0

    public static let size = 0x40_0000

    public init(image: [UInt8]) {
        flash = Array((image + [UInt8](repeating: 0xFF, count: max(0, Self.size - image.count))).prefix(Self.size))
    }

    @inline(__always)
    func index(_ qa: Bool, _ offset: Int) -> Int {
        let mode = controlLatch & 0x04 != 0 ? Int(controlLatch >> 1 & 1) : (qa ? 0 : 1)
        return (offset & 0x3FFF) | Int(pageLatch) << 14 | mode << 21
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        guard case .rom(let qa) = access.select else { return nil }
        return flash[index(qa, access.offset)]
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            switch access.offset {
            case 0x00: pageLatch = value & 0x7F
            case 0x08: controlLatch = value & 0x07
            default: break
            }
        case .rom(let qa):
            flash[index(qa, access.offset)] = value
        default:
            break
        }
    }

    public func reset(powerOn: Bool) {
        pageLatch = 0
        controlLatch = 0
    }

    public struct State: Codable, Sendable {
        var pageLatch: UInt8
        var controlLatch: UInt8
    }

    // The flash isn't saved (it's 4MB): only the latches.
    public var savedState: DeviceState { .megaGames(State(pageLatch: pageLatch, controlLatch: controlLatch)) }

    public func restore(_ state: DeviceState) {
        guard case .megaGames(let s) = state else { return }
        pageLatch = s.pageLatch
        controlLatch = s.controlLatch
    }
}

/// Slogger's Stop Press 64: the desktop publisher, its ROMs paged 16K at a
/// time through the even page, with 8K of RAM in the odd page.
///
///     &FCFA R/W: the page register.
public final class StopPress64Cartridge: Cartridge {
    public let name = "Stop Press 64"
    let rom: [UInt8]
    var ram = [UInt8](repeating: 0, count: 0x2000)
    var page: UInt8 = 0

    public init(rom: [UInt8]) {
        // Whole 16K pages, as many as the image fills.
        let pages = max(1, (rom.count + 0x3FFF) / 0x4000)
        self.rom = Array((rom + [UInt8](repeating: 0xFF, count: pages * 0x4000)).prefix(pages * 0x4000))
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        switch access.select {
        case .fred:
            return access.offset == 0xFA ? page : nil
        case .rom(false):
            return rom[(Int(page) << 14 | (access.offset & 0x3FFF)) % rom.count]
        case .rom(true):
            return ram[access.offset & 0x1FFF]
        default:
            return nil
        }
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .fred:
            if access.offset == 0xFA { page = value }
        case .rom(true):
            ram[access.offset & 0x1FFF] = value
        default:
            break
        }
    }

    public func reset(powerOn: Bool) {
        page = 0
        if powerOn { ram = [UInt8](repeating: 0, count: 0x2000) }
    }

    public struct State: Codable, Sendable {
        var ram: [UInt8]
        var page: UInt8
    }

    public var savedState: DeviceState { .stopPress64(State(ram: ram, page: page)) }

    public func restore(_ state: DeviceState) {
        guard case .stopPress64(let s) = state else { return }
        if s.ram.count == ram.count { ram = s.ram }
        page = s.page
    }
}
