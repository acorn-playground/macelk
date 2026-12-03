// Disc interfaces in a cartridge: a WD1770 and two 5¼-inch drives, with the
// interface's own DFS in the slot's two pages. After MAME's
// electron/cart/ap34.cpp, peg400.cpp and stlefs.cpp (Nigel Barnes,
// BSD-3-Clause). The ROMs are the user's: MacElk includes none.
//
// All three put the 1770's drive latch at &FCC0 and its registers at
// &FCC4-&FCC7, as the Plus 3 does:
//
//     &FCC0 W: b0 drive 0, b1 drive 1, b2 the upper side, b3 single
//              density; b4 and b5 differ (below).
//
// - P.R.E.S. Advanced Plus 3/4 (AP34): b5 clear holds the 1770 in reset.
//   Neither the 1770's DRQ nor its INTRQ is connected: its DFS polls. 4K
//   of RAM at &B000-&BFFF in the even page.
// - Slogger Pegasus 400: b4 sends DRQ to NMI; b5 loads the head (the 1770
//   isn't reset by it). 2K of RAM at &B800-&BFFF in the even page.
// - Solidisk EFS: b5 clear holds the 1770 in reset; DRQ is the NMI and
//   INTRQ the IRQ.

public final class DiscCartridge: Cartridge {
    public enum Model: String, Codable, Sendable, CaseIterable {
        case ap34
        case pegasus400
        case solidiskEFS

        public var displayName: String {
            switch self {
            case .ap34: "P.R.E.S. Advanced Plus 3/4"
            case .pegasus400: "Slogger Pegasus 400"
            case .solidiskEFS: "Solidisk EFS"
            }
        }

        /// The RAM in the even page: where it starts (offset in the page)
        /// and how big it is.
        var ram: (start: Int, size: Int)? {
            switch self {
            case .ap34: (0x3000, 0x1000)
            case .pegasus400: (0x3800, 0x0800)
            case .solidiskEFS: nil
            }
        }
    }

    public let model: Model
    public let fdc: WD1770
    public var drives: [DiscDrive] { fdc.drives }
    public var name: String { model.displayName }
    /// The two pages' ROMs: the even page's, then the odd's.
    let rom: [UInt8]
    var ram: [UInt8]
    /// Pegasus 400: DRQ is sent to NMI.
    var drqNMI = false

    /// `rom`: 16K (the even page; the odd's mirrors it), 8K (mirrored
    /// throughout), or 32K (both pages).
    public init(model: Model, rom: [UInt8], drives: [DiscDrive] = [DiscDrive(id: 0), DiscDrive(id: 1)]) {
        self.model = model
        var image = rom
        if image.count <= 0x2000 { image = Array((image + [UInt8](repeating: 0xFF, count: 0x2000)).prefix(0x2000)); image += image }
        if image.count <= 0x4000 { image = Array((image + [UInt8](repeating: 0xFF, count: 0x4000)).prefix(0x4000)); image += image }
        self.rom = Array(image.prefix(0x8000))
        ram = [UInt8](repeating: 0, count: model.ram?.size ?? 0)
        fdc = WD1770(drives: drives)
    }

    @inline(__always)
    func ramIndex(_ access: CartridgeAccess) -> Int? {
        guard case .rom(qa: false) = access.select, let r = model.ram,
              access.offset >= r.start, access.offset < r.start + r.size else { return nil }
        return access.offset - r.start
    }

    public func read(_ access: CartridgeAccess) -> UInt8? {
        switch access.select {
        case .rom(let qa):
            if let i = ramIndex(access) { return ram[i] }
            return rom[(qa ? 0x4000 : 0) | (access.offset & 0x3FFF)]
        case .fred:
            if access.offset & 0xFC == 0xC4 { return fdc.read(access.offset & 3) }
            return nil
        default:
            return nil
        }
    }

    public func peek(_ access: CartridgeAccess) -> UInt8? {
        if access.select == .fred, access.offset & 0xFC == 0xC4 { return fdc.peek(access.offset & 3) }
        return read(access)
    }

    public func write(_ access: CartridgeAccess, _ value: UInt8) {
        switch access.select {
        case .rom:
            if let i = ramIndex(access) { ram[i] = value }
        case .fred:
            switch access.offset & 0xFC {
            case 0xC0:
                if model == .pegasus400 {
                    drqNMI = value & 0x10 != 0
                    // Bit 5 is head load here, not reset.
                    fdc.writeControl(value | 0x20, layout: .acorn1770)
                } else {
                    fdc.writeControl(value, layout: .acorn1770)
                }
            case 0xC4:
                fdc.write(access.offset & 3, value)
            default:
                break
            }
        default:
            break
        }
    }

    public func tick() {
        fdc.tick()
    }

    public var nmi: Bool {
        switch model {
        case .ap34: false
        case .pegasus400: drqNMI && fdc.drq
        case .solidiskEFS: fdc.drq
        }
    }

    public var irq: Bool { model == .solidiskEFS && fdc.intrq }

    public func reset(powerOn: Bool) {
        if powerOn {
            fdc.powerOnReset()
            drqNMI = false
            if model == .pegasus400 { fdc.writeControl(0x20, layout: .acorn1770) }
        }
    }

    public struct State: Codable, Sendable {
        var fdc: WD1770.State
        var ram: [UInt8]
        var drqNMI: Bool
    }

    public var savedState: DeviceState { .discCartridge(State(fdc: fdc.state, ram: ram, drqNMI: drqNMI)) }

    public func restore(_ state: DeviceState) {
        guard case .discCartridge(let s) = state else { return }
        fdc.restore(s.fdc)
        if s.ram.count == ram.count { ram = s.ram }
        drqNMI = s.drqNMI
    }
}
