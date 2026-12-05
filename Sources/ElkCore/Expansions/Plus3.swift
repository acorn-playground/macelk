// The Acorn Plus 3 (ALA13): a WD1770 disc controller and a 3.5" drive (and
// a socket for a second), with Acorn's ADFS in page 4. After MAME's
// electron/plus3.cpp (Nigel Barnes, BSD-3-Clause).
//
//     &FCC0 W: drive control: b0 drive 0, b1 drive 1, b2 the upper side,
//              b3 single density, b5 clear holds the 1770 in reset (the
//              same as Acorn's 1770 board for the BBC Micro).
//     &FCC4-&FCC7: the 1770's registers.
//
// The 1770's interrupt is the NMI. A DFS can be fitted alongside ADFS (in
// another page): ACP's 1770 DFS, as Elkulator offers, which keeps its
// workspace in its own page, so that page is writable.

#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

public final class Plus3: Expansion {
    public let fdc: WD1770
    public var drives: [DiscDrive] { fdc.drives }

    /// A ROM the Plus 3 provides: its page, image, and whether it can be
    /// written (RAM).
    public struct PagedROM: Sendable {
        public var page: UInt8
        public var image: [UInt8]
        public var writable: Bool

        public init(page: UInt8, image: [UInt8], writable: Bool = false) {
            self.page = page
            self.image = Array((image + [UInt8](repeating: 0xFF, count: 0x4000)).prefix(0x4000))
            self.writable = writable
        }
    }

    var roms: [PagedROM]

    public init(roms: [PagedROM], drives: [DiscDrive] = [DiscDrive(id: 0), DiscDrive(id: 1)]) {
        self.roms = roms
        fdc = WD1770(drives: drives)
    }

    @inline(__always)
    func romIndex(_ page: UInt8) -> Int? {
        roms.firstIndex { $0.page == page }
    }

    public func read(_ address: UInt16, page: UInt8) -> UInt8? {
        if address < 0xC000 {
            return romIndex(page).map { roms[$0].image[Int(address & 0x3FFF)] }
        }
        switch address {
        case 0xFCC0:
            // The drive latch is write only, but reads &FF (as in MAME):
            // ADFS looks for the Plus 3 by checking bits 0-1 aren't 0.
            return 0xFF
        case 0xFCC4...0xFCC7:
            return fdc.read(Int(address & 3))
        default:
            return nil
        }
    }

    public func peek(_ address: UInt16, page: UInt8) -> UInt8? {
        if address >= 0xFCC4 && address <= 0xFCC7 {
            return fdc.peek(Int(address & 3))
        }
        return read(address, page: page)
    }

    public func write(_ address: UInt16, _ value: UInt8, page: UInt8) {
        if address < 0xC000 {
            if let i = romIndex(page), roms[i].writable {
                roms[i].image[Int(address & 0x3FFF)] = value
            }
            return
        }
        switch address {
        case 0xFCC0:
            fdc.writeControl(value, layout: .acorn1770)
        case 0xFCC4...0xFCC7:
            fdc.write(Int(address & 3), value)
        default:
            break
        }
    }

    public func tick() {
        fdc.tick()
    }

    public var nmi: Bool { fdc.nmi }

    public func reset(powerOn: Bool) {
        if powerOn {
            fdc.powerOnReset()
        }
    }

    public struct State: Codable, Sendable {
        var fdc: WD1770.State
        /// The writable pages' contents (the DFS's workspace).
        var ram: [UInt8: Data]
    }

    public var savedState: DeviceState {
        var ram: [UInt8: Data] = [:]
        for rom in roms where rom.writable {
            ram[rom.page] = Data(rom.image)
        }
        return .plus3(State(fdc: fdc.state, ram: ram))
    }

    public func restore(_ state: DeviceState) {
        guard case .plus3(let s) = state else { return }
        fdc.restore(s.fdc)
        for i in roms.indices where roms[i].writable {
            if let data = s.ram[roms[i].page], data.count == 0x4000 {
                roms[i].image = [UInt8](data)
            }
        }
    }
}
