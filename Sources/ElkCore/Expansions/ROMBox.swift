#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

/// Sideways ROM (and RAM) sockets on the expansion port: Slogger's ROMBox
/// and its kind. Each socket is one paged ROM page (0-7 or 12-15; the ULA
/// keeps 8-11), holding a ROM image or 16K of RAM. As MAME's
/// electron/rombox.cpp (Nigel Barnes, BSD-3-Clause), which takes the page
/// selected from writes to &FE05; here the machine passes it in.
public final class ROMBox: Expansion {
    public struct Socket: Sendable, Equatable, Codable {
        /// The page, 0-7 or 12-15.
        public var page: UInt8
        /// The ROM's name, or "RAM".
        public var name: String
        /// 16K: the ROM (an 8K one appears twice), or RAM's contents.
        public var image: [UInt8]
        public var writable: Bool

        public init(page: UInt8, name: String, image: [UInt8]) {
            self.page = page
            self.name = name
            self.image = ROMCartridge.pad(image).prefix(0x4000).map { $0 }
            writable = false
        }

        /// 16K of sideways RAM.
        public init(ramAt page: UInt8) {
            self.page = page
            name = "RAM"
            image = [UInt8](repeating: 0, count: 0x4000)
            writable = true
        }
    }

    var sockets: [Socket]
    /// By page: the socket's index, or -1.
    var byPage = [Int](repeating: -1, count: 16)

    public init(sockets: [Socket]) {
        self.sockets = sockets
        for (index, socket) in sockets.enumerated() where socket.page < 16 && !(8...11).contains(socket.page) {
            byPage[Int(socket.page)] = index
        }
    }

    public func read(_ address: UInt16, page: UInt8) -> UInt8? {
        guard address >= 0x8000 && address < 0xC000 else { return nil }
        let index = byPage[Int(page & 0x0F)]
        guard index >= 0 else { return nil }
        return sockets[index].image[Int(address & 0x3FFF)]
    }

    public func peek(_ address: UInt16, page: UInt8) -> UInt8? {
        read(address, page: page)
    }

    public func write(_ address: UInt16, _ value: UInt8, page: UInt8) {
        guard address >= 0x8000 && address < 0xC000 else { return }
        let index = byPage[Int(page & 0x0F)]
        guard index >= 0, sockets[index].writable else { return }
        sockets[index].image[Int(address & 0x3FFF)] = value
    }

    public struct State: Codable, Sendable {
        /// The RAM sockets' contents, by page.
        var ram: [UInt8: Data]
    }

    public var savedState: DeviceState {
        var ram: [UInt8: Data] = [:]
        for socket in sockets where socket.writable {
            ram[socket.page] = Data(socket.image)
        }
        return .romBox(State(ram: ram))
    }

    public func restore(_ state: DeviceState) {
        guard case .romBox(let s) = state else { return }
        for i in sockets.indices where sockets[i].writable {
            if let data = s.ram[sockets[i].page], data.count == 0x4000 {
                sockets[i].image = [UInt8](data)
            }
        }
    }
}

/// First Byte's joystick interface: one Atari-style digital joystick, read
/// at &FCC0 (bits 0-4: up, down, left, right, fire; low when pressed). As
/// MAME's electron/fbjoy.cpp (Nigel Barnes, BSD-3-Clause).
public final class FirstByteJoystick: Expansion {
    var state: UInt8 = 0xFF

    public init() {}

    public func read(_ address: UInt16, page: UInt8) -> UInt8? {
        address == 0xFCC0 ? state : nil
    }

    public func peek(_ address: UInt16, page: UInt8) -> UInt8? {
        read(address, page: page)
    }

    public func write(_ address: UInt16, _ value: UInt8, page: UInt8) {}

    /// The stick's direction (past halfway; x and y from -1, left or down,
    /// to 1, right or up) and the fire button.
    public func setJoystick(x: Double, y: Double, fire: Bool) {
        var pressed: UInt8 = 0
        if y > 0.5 { pressed |= 0x01 }
        if y < -0.5 { pressed |= 0x02 }
        if x < -0.5 { pressed |= 0x04 }
        if x > 0.5 { pressed |= 0x08 }
        if fire { pressed |= 0x10 }
        state = ~pressed
    }

    public struct State: Codable, Sendable {
        var state: UInt8
    }

    public var savedState: DeviceState { .firstByteJoystick(State(state: state)) }

    public func restore(_ state: DeviceState) {
        guard case .firstByteJoystick(let s) = state else { return }
        self.state = s.state
    }
}

/// First Byte's printer interface: a Centronics port on the expansion
/// connector, where the Plus 1 has its (&FC71 data, &FC72 b7 busy). After
/// MAME's electron/fbprint.cpp (Nigel Barnes, BSD-3-Clause). The printer's
/// never busy. It needs a printer driver: First Byte's, or the user's own.
public final class FirstBytePrinter: Expansion {
    /// Each byte printed.
    public var onPrinterByte: ((UInt8) -> Void)?

    public init() {}

    public func read(_ address: UInt16, page: UInt8) -> UInt8? {
        address == 0xFC72 ? 0x7F : nil
    }

    public func peek(_ address: UInt16, page: UInt8) -> UInt8? {
        read(address, page: page)
    }

    public func write(_ address: UInt16, _ value: UInt8, page: UInt8) {
        if address == 0xFC71 { onPrinterByte?(value) }
    }
}
