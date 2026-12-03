import Testing
@testable import ElkCore

@Suite struct SDCardTests {
    /// Sends bytes through the cartridge's port as MMFS does: write &FC80,
    /// wait while &FC81 says busy, read &FC80.
    final class Port {
        let cart: ElkSDCartridge
        init(_ cart: ElkSDCartridge) { self.cart = cart }

        func send(_ byte: UInt8) -> UInt8 {
            cart.write(CartridgeAccess(.fred, offset: 0x80), byte)
            var waited = 0
            while cart.read(CartridgeAccess(.fred, offset: 0x81))! & 1 != 0 {
                cart.tick()
                waited += 1
                precondition(waited < 100)
            }
            return cart.read(CartridgeAccess(.fred, offset: 0x80))!
        }

        /// A command, and its R1 (the first byte that isn't &FF).
        func command(_ index: UInt8, _ argument: UInt32 = 0, crc: UInt8 = 0x01) -> UInt8 {
            _ = send(0xFF)
            for byte in [0x40 | index, UInt8(argument >> 24), UInt8(argument >> 16 & 0xFF),
                         UInt8(argument >> 8 & 0xFF), UInt8(argument & 0xFF), crc] {
                _ = send(byte)
            }
            for _ in 0..<8 {
                let r = send(0xFF)
                if r != 0xFF { return r }
            }
            return 0xFF
        }

        func waitForToken() -> Bool {
            for _ in 0..<100 where send(0xFF) == 0xFE { return true }
            return false
        }
    }

    static func card(blocks: Int = 4096) -> (MemorySDCardStorage, Port) {
        var bytes = [UInt8](repeating: 0, count: blocks * 512)
        for block in 0..<blocks { bytes[block * 512] = UInt8(block & 0xFF); bytes[block * 512 + 511] = 0xEE }
        let storage = MemorySDCardStorage(bytes: bytes)
        return (storage, Port(ElkSDCartridge(rom: [], storage: storage)))
    }

    static func initialise(_ port: Port) {
        #expect(port.command(0, crc: 0x95) == 0x01)
        #expect(port.command(8, 0x1AA, crc: 0x87) == 0x01)
        // R7's rest: the voltage and the check pattern.
        let r7 = (0..<4).map { _ in port.send(0xFF) }
        #expect(r7 == [0, 0, 1, 0xAA])
        #expect(port.command(55) == 0x01)
        #expect(port.command(41, 0x4000_0000) == 0x00)
        #expect(port.command(58) == 0x00)
        // OCR: high capacity.
        #expect(port.send(0xFF) & 0x40 != 0)
    }

    @Test func initialisesAndReads() {
        let (_, port) = Self.card()
        Self.initialise(port)
        #expect(port.command(17, 300) == 0x00)
        #expect(port.waitForToken())
        let block = (0..<512).map { _ in port.send(0xFF) }
        #expect(block[0] == UInt8(300 & 0xFF))
        #expect(block[511] == 0xEE)
        _ = port.send(0xFF); _ = port.send(0xFF)                // CRC
    }

    @Test func writes() {
        let (storage, port) = Self.card()
        Self.initialise(port)
        #expect(port.command(24, 7) == 0x00)
        _ = port.send(0xFF)
        _ = port.send(0xFE)
        for i in 0..<512 { _ = port.send(UInt8(i & 0xFF) ^ 0x33) }
        _ = port.send(0xFF); _ = port.send(0xFF)                // CRC
        #expect(port.send(0xFF) & 0x1F == 0x05)                 // accepted
        var busy = 0
        while port.send(0xFF) == 0x00 { busy += 1 }
        #expect(storage.readBlock(7) == (0..<512).map { UInt8($0 & 0xFF) ^ 0x33 })
    }

    @Test func readsSeveralBlocks() {
        let (_, port) = Self.card()
        Self.initialise(port)
        #expect(port.command(18, 10) == 0x00)
        for block in 10..<13 {
            #expect(port.waitForToken())
            let data = (0..<512).map { _ in port.send(0xFF) }
            #expect(data[0] == UInt8(block))
            _ = port.send(0xFF); _ = port.send(0xFF)
        }
        #expect(port.command(12) == 0x00)
    }

    @Test func noCardOrUnknownCommand() {
        let cart = ElkSDCartridge(rom: [], storage: nil)
        let port = Port(cart)
        #expect(port.command(0, crc: 0x95) == 0x01)
        #expect(port.command(17, 0) & 0x04 != 0)
        let (_, other) = Self.card()
        Self.initialise(other)
        #expect(other.command(42) == 0x04)
    }

    @Test func slowClockTakesLonger() {
        let cart = ElkSDCartridge(rom: [], storage: nil)
        cart.write(CartridgeAccess(.fred, offset: 0x80), 0xFF)
        var slow = 0
        while cart.read(CartridgeAccess(.fred, offset: 0x81))! & 1 != 0 { cart.tick(); slow += 1 }
        cart.write(CartridgeAccess(.fred, offset: 0x81), 1)
        cart.write(CartridgeAccess(.fred, offset: 0x80), 0xFF)
        var fast = 0
        while cart.read(CartridgeAccess(.fred, offset: 0x81))! & 1 != 0 { cart.tick(); fast += 1 }
        #expect(slow == 32 && fast == 2)
    }
}
