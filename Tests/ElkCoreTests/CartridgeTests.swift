// (The cartridges on their own are tested in core/src/expansions/tests.rs.)

import Foundation
import Testing
@testable import ElkCore

@Suite struct DiscCartridgeTests {
    /// A DFS disc whose first sector is a pattern.
    static func patternDisc() throws -> Disc {
        var image = [UInt8](repeating: 0, count: 80 * 10 * 256)
        for i in 0..<256 { image[i] = UInt8(i) ^ 0x5A }
        return try Disc.fromImage(image, format: .ssd)
    }

    /// Reads sector 0 of drive 0 by polling the cartridge's 1770, as AP34's
    /// DFS does, into &0A00.
    static func readSector(control: UInt8) -> [UInt8] {
        [0x78,                          // SEI
         0xA9, control, 0x8D, 0xC0, 0xFC,  // LDA #control: STA &FCC0
         0xA9, 0x00, 0x8D, 0xC4, 0xFC,  // LDA #0: STA &FCC4 (restore)
         0xAD, 0xC4, 0xFC, 0x29, 0x01, 0xD0, 0xF9,  // wait while busy
         0xA9, 0x00, 0x8D, 0xC6, 0xFC,  // sector 0
         0xA0, 0x00,                    // LDY #0
         0xA9, 0x80, 0x8D, 0xC4, 0xFC,  // read sector
         0xAD, 0xC4, 0xFC,              // loop: LDA status
         0x4A, 0x90, 0x0C,              // LSR: BCC done (not busy)
         0x4A, 0x90, 0xF7,              // LSR: BCC loop (no DRQ)
         0xAD, 0xC7, 0xFC,              // LDA data
         0x99, 0x00, 0x0A,              // STA &A00,Y
         0xC8, 0xD0, 0xEE,              // INY: BNE loop
         0x58, 0x60]                    // done: CLI: RTS
    }

    @Test(arguments: [(DiscCartridge.Model.ap34, UInt8(0x29)), (.pegasus400, 0x09), (.solidiskEFS, 0x29)])
    func readsASector(model: DiscCartridge.Model, control: UInt8) throws {
        let machine = bootedElectron {
            $0.plus1 = true
            $0.cartridges = [.disc(model, rom: [UInt8](repeating: 0xFF, count: 0x4000)), nil]
        }
        #expect(machine.drives.count == 2)
        machine.insertDisc(try Self.patternDisc())
        _ = machine.call(Self.readSector(control: control))
        let sector = (0..<256).map { machine.peek(UInt16(0xA00 + $0)) }
        #expect(sector == (0..<256).map { UInt8($0) ^ 0x5A })
        #expect(machine.screen.contains(">"))
    }
}

@Suite struct ClickTests {
    /// Held down, the button keeps the CPU taking interrupts; let go, the
    /// machine carries on.
    @Test func buttonInterruptsTheMachine() {
        let machine = bootedElectron {
            $0.plus1 = true
            $0.cartridges = [nil, .click(rom: [], ram: nil)]
        }
        let handler = UInt16(machine.peek(0xFFFE)) | UInt16(machine.peek(0xFFFF)) << 8
        func interrupts() -> Int {
            var count = 0
            var last: UInt16 = 0
            for _ in 0..<40_000 {
                machine.run(cycles: 1)
                let address = machine.instructionAddress
                if address == handler && last != handler { count += 1 }
                last = address
            }
            return count
        }
        let idle = interrupts()
        machine.setClickButton(true)
        let held = interrupts()
        machine.setClickButton(false)
        machine.run(seconds: 0.1)
        #expect(held > idle + 10, "idle \(idle), held \(held)")
        machine.typeAndWait("PRINT 6*7\n")
        #expect(machine.screen.contains("        42"))
    }
}

@Suite struct FirstBytePrinterTests {
    @Test func printsWhatsWrittenToItsPort() {
        let machine = bootedElectron { $0.printerInterface = .firstByte }
        var printed: [UInt8] = []
        machine.firstBytePrinter?.onPrinterByte = { printed.append($0) }
        // Wait while busy (&FC72 b7), then send each of "HI\r".
        let code: [UInt8] = [0xA2, 0x00,                    // LDX #0
                             0x2C, 0x72, 0xFC, 0x30, 0xFB,  // wait: BIT &FC72: BMI wait
                             0xBD, 0x20, 0x09,              // LDA &920,X
                             0x8D, 0x71, 0xFC,              // STA &FC71
                             0xE8, 0xE0, 0x03, 0xD0, 0xF0,  // INX: CPX #3: BNE wait
                             0x60]
        for (i, b) in [UInt8(0x48), 0x49, 0x0D].enumerated() { machine.poke(UInt16(0x920 + i), b) }
        _ = machine.call(code)
        #expect(printed == [0x48, 0x49, 0x0D])
        #expect(machine.peek(0xFC72) & 0x80 == 0)
    }
}
