import Foundation
import Testing
@testable import ElkCore
import ElkROMs

/// A 16K service ROM that answers *HELP with `message`.
func helpROM(title: String, message: String) -> [UInt8] {
    var rom = [UInt8](repeating: 0xFF, count: 0x4000)
    var bytes: [UInt8] = [0x60, 0, 0]                    // no language
    bytes += [0x4C, 0, 0]                                 // JMP service (patched)
    bytes += [0x82]                                       // service ROM, 6502
    bytes += [UInt8(9 + title.utf8.count)]                // copyright offset
    bytes += [1]                                          // version
    bytes += Array(title.utf8) + [0]
    bytes += Array("(C)MacElk".utf8) + [0]
    let service = 0x8000 + bytes.count
    bytes[4] = UInt8(service & 0xFF)
    bytes[5] = UInt8(service >> 8)
    let messageAddress = service + 28
    bytes += [0xC9, 0x09, 0xD0, 23,                       // CMP #9: BNE out
              0x48, 0x8A, 0x48, 0x98, 0x48,               // PHA: TXA: PHA: TYA: PHA
              0xA2, 0x00,                                 // LDX #0
              0xBD, UInt8(messageAddress & 0xFF), UInt8(messageAddress >> 8), // loop: LDA message,X
              0xF0, 0x06,                                 // BEQ done
              0x20, 0xE3, 0xFF,                           // JSR OSASCI
              0xE8, 0xD0, 0xF5,                           // INX: BNE loop
              0x68, 0xA8, 0x68, 0xAA, 0x68,               // done: PLA: TAY: PLA: TAX: PLA
              0x60]                                       // out: RTS
    precondition(0x8000 + bytes.count == messageAddress)
    bytes += Array(("\r" + message + "\r").utf8) + [0]
    rom.replaceSubrange(0..<bytes.count, with: bytes)
    return rom
}

extension Electron {
    /// Runs machine code at &0900 (from BASIC, with CALL); the result is
    /// what it leaves at &70 onwards.
    func call(_ code: [UInt8], results: Int = 1) -> [UInt8] {
        for (i, byte) in code.enumerated() {
            poke(UInt16(0x900 + i), byte)
        }
        typeAndWait("CALL &900\n")
        return (0..<results).map { peek(UInt16(0x70 + $0)) }
    }

    /// Code that selects `page` (by way of 12, as from BASIC's page the
    /// ULA needs), runs `body`, and puts BASIC back.
    static func paged(_ page: UInt8, _ body: [UInt8]) -> [UInt8] {
        [0xA5, 0xF4, 0x48,                                // LDA &F4: PHA
         0xA9, 0x0C, 0x8D, 0x05, 0xFE,                    // LDA #12: STA &FE05
         0xA9, page, 0x85, 0xF4, 0x8D, 0x05, 0xFE]        // LDA #page: STA &F4: STA &FE05
            + body
            + [0x68, 0x85, 0xF4, 0x8D, 0x05, 0xFE,        // PLA: STA &F4: STA &FE05
               0x60]                                      // RTS
    }
}

@Suite struct PeripheralTests {
    @Test func firstByteJoystick() {
        let machine = bootedElectron { $0.joystickInterface = .firstByte }
        // Up, left and fire: bits 0, 2 and 4 low.
        machine.setJoystick(0, x: -1, y: 1, fire: true)
        machine.typeAndWait("PRINT ?&FCC0 AND 31\n")
        #expect(machine.screenText().contains("        10"), "\(machine.screenText())")
        machine.setJoystick(0, x: 0, y: 0, fire: false)
        machine.typeAndWait("PRINT ?&FCC0 AND 31\n")
        #expect(machine.screenText().contains("        31"))
    }

    @Test func romBoxROM() {
        let machine = bootedElectron {
            $0.romBox = [ROMBox.Socket(page: 5, name: "Test", image: helpROM(title: "Test", message: "ROMBOX SOCKET"))]
        }
        machine.typeAndWait("*HELP\n")
        #expect(machine.screen.contains("ROMBOX SOCKET"), "\(machine.screenText())")
    }

    /// Sideways RAM in a socket: written and read back with its page
    /// selected; and a ROM image written there is found after BREAK.
    @Test func romBoxRAM() {
        let machine = bootedElectron { $0.romBox = [ROMBox.Socket(ramAt: 6)] }
        let result = machine.call(Electron.paged(6, [0xA9, 0x5A, 0x8D, 0x00, 0xA0,   // LDA #&5A: STA &A000
                                                     0xAD, 0x00, 0xA0, 0x85, 0x70]))  // LDA &A000: STA &70
        #expect(result == [0x5A])
        // A ROM, copied in 256 bytes at a time from &3000.
        let rom = helpROM(title: "RAM", message: "LOADED INTO SWRAM")
        for (i, byte) in rom.prefix(0x100).enumerated() {
            machine.poke(UInt16(0x3000 + i), byte)
        }
        _ = machine.call(Electron.paged(6, [0xA0, 0x00,                       // LDY #0
                                            0xB9, 0x00, 0x30,                 // loop: LDA &3000,Y
                                            0x99, 0x00, 0x80,                 // STA &8000,Y
                                            0xC8, 0xD0, 0xF7]))               // INY: BNE loop
        machine.pressBreak()
        machine.runUntilIdle()
        machine.typeAndWait("*HELP\n")
        #expect(machine.screen.contains("LOADED INTO SWRAM"), "\(machine.screenText())")
    }

    @Test func batteryBackedRAM() {
        var contents = helpROM(title: "ABR", message: "BATTERY BACKED")
        contents += [UInt8](repeating: 0xFF, count: 0x4000)
        var saved: (Int, [UInt8])?
        let machine = bootedElectron {
            $0.plus1 = true
            $0.cartridges[1] = .batteryBackedRAM(contents: contents)
        }
        machine.onBatteryRAMChange = { saved = ($0, $1) }
        machine.typeAndWait("*HELP\n")
        #expect(machine.screen.contains("BATTERY BACKED"), "\(machine.screenText())")
        // The rear slot's upper page is 1: written, then kept.
        _ = machine.call(Electron.paged(1, [0xA9, 0x42, 0x8D, 0x34, 0x92]))   // LDA #&42: STA &9234
        machine.run(seconds: 0.1)
        #expect(saved?.0 == 1)
        #expect(saved?.1[0x5234] == 0x42)
        // Locked (&FCDF): writes to the upper page are ignored.
        _ = machine.call([0x8D, 0xDF, 0xFC] + Electron.paged(1, [0xA9, 0x43, 0x8D, 0x34, 0x92,
                                                                 0xAD, 0x34, 0x92, 0x85, 0x70]))
        #expect(machine.peek(0x70) == 0x42)
    }

    @Test func quarterMegRAM() {
        let machine = bootedElectron {
            $0.plus1 = true
            $0.cartridges[0] = .quarterMegRAM
        }
        // The front slot's pages are 2 and 3. Bank 3 gets &5A, bank 9 &A5;
        // then bank 3 is read back.
        let result = machine.call(Electron.paged(2, [
            0xA9, 0x03, 0x8D, 0xFC, 0xFC, 0xA9, 0x5A, 0x8D, 0x00, 0x80,   // bank 3: &8000 = &5A
            0xA9, 0x09, 0x8D, 0xFC, 0xFC, 0xA9, 0xA5, 0x8D, 0x00, 0x80,   // bank 9: &8000 = &A5
            0xAD, 0x00, 0x80, 0x85, 0x71,                                 // &71 = bank 9's
            0xA9, 0x03, 0x8D, 0xFC, 0xFC, 0xAD, 0x00, 0x80, 0x85, 0x70,   // &70 = bank 3's
        ]), results: 2)
        #expect(result == [0x5A, 0xA5])
    }
}

@Suite struct TubeTests {
    /// The Second Processor starts and sends its banner through register
    /// 1, which the host reads at &FCE1 when &FCE0's bit 7 says there's a
    /// byte.
    @Test func secondProcessorSendsItsBanner() {
        let tube = TubeCartridge(hostROM: nil, clientROM: ElkROMs.data(.tube110))
        tube.reset(powerOn: true)
        var text = ""
        for _ in 0..<200_000 {
            tube.tick()
            if let status = tube.read(CartridgeAccess(.fred, offset: 0xE0)), status & 0x80 != 0,
               let byte = tube.read(CartridgeAccess(.fred, offset: 0xE1)) {
                text.append(Character(UnicodeScalar(byte)))
            }
        }
        #expect(text.contains("Acorn TUBE 6502 64K"), "\(text.debugDescription)")
    }

    /// Fitted in a Plus 1's slot, the cartridge's host registers are at
    /// &FCE0-&FCEF; with no host ROM in page 13, the OS still starts.
    @Test func tubeCartridgeInPlus1() {
        let machine = bootedElectron {
            $0.plus1 = true
            $0.cartridges[0] = .tube(hostROM: nil)
        }
        #expect(machine.screen.contains("BASIC"))
        #expect(machine.plus1?.slots[0] is TubeCartridge)
    }
}

@Suite struct PrinterTests {
    /// VDU 2 sends what's printed to the Plus 1's printer port.
    @Test func plus1Prints() {
        let machine = bootedElectron { $0.plus1 = true }
        var printed: [UInt8] = []
        machine.plus1?.onPrinterByte = { printed.append($0) }
        machine.typeAndWait("VDU 2:PRINT \"HELLO PRINTER\":VDU 3\n")
        machine.run(seconds: 0.5)
        let text = String(decoding: printed, as: UTF8.self)
        #expect(text.contains("HELLO PRINTER"), "\(text.debugDescription)")
    }
}

@Suite struct DiscDriveSoundTests {
    /// The loudest sample while the Plus 3 catalogues a disc.
    func loudness(sounds: Bool) throws -> Float {
        let machine = bootedElectron { $0.plus3 = .adfs }
        machine.insertDisc(try Disc.fromImage(BlankDisc.adfsM.image(title: "Noise"), format: BlankDisc.adfsM.format))
        if sounds {
            machine.discDriveSounds = try #require(ElkROMs.discDriveSounds())
        }
        let ring = SampleRing(capacity: 48_000 * 4)
        machine.attachAudio(sampleRate: 48_000, ring: ring)
        machine.type("*CAT\n")
        machine.run(seconds: 2)
        var buffer = [Float](repeating: 0, count: 48_000 * 4)
        let count = buffer.withUnsafeMutableBufferPointer { ring.read(into: $0) }
        return buffer.prefix(count).map(abs).max() ?? 0
    }

    @Test func drivesAreHeard() throws {
        let quiet = try loudness(sounds: false)
        let noisy = try loudness(sounds: true)
        #expect(noisy > quiet + 0.01, "quiet \(quiet), with sounds \(noisy)")
    }
}
