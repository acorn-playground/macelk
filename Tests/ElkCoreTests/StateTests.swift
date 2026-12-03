import Foundation
import Testing
@testable import ElkCore
import ElkROMs

/// What a machine looks like, to compare two that should be identical.
private func fingerprint(_ m: Electron) -> [UInt8] {
    var bytes = (0..<0x8000).map { m.peekScreen(UInt16($0)) }
    bytes += (0..<0x8000).map { m.peek(UInt16($0)) }
    let s = m.cpu.snapshot
    bytes += [m.cpu.a, m.cpu.x, m.cpu.y, m.cpu.s, UInt8(s.pc & 0xFF), UInt8(s.pc >> 8)]
    bytes += withUnsafeBytes(of: m.cycles) { Array($0) }
    return bytes
}

@Suite struct StateTests {
    /// A restored machine carries on exactly as the original does, with
    /// every expansion busy (a disc being read, the sound expansion
    /// playing, the ADC converting).
    @Test func restoredMachineContinuesExactly() throws {
        let configure: (inout Electron.Configuration) -> Void = {
            $0.plus1 = true
            $0.cartridges[0] = .soundExpansion
            $0.plus3 = .adfs
            $0.memory = .turbo
        }
        let a = bootedElectron(configure)
        a.insertDisc(try Disc.fromImage(BlankDisc.adfsM.image(title: "State"), format: BlankDisc.adfsM.format))
        a.type("10 PRINT ADVAL(1)\n20 GOTO 10\nSAVE \"P\"\n*CAT\nRUN\n")
        a.run(seconds: 3.3)
        let saved = a.snapshot()

        var bConfiguration = Electron.Configuration(roms: ElkROMs.all)
        configure(&bConfiguration)
        let b = Electron(configuration: bConfiguration)
        try b.restore(saved)
        #expect(fingerprint(a) == fingerprint(b))

        a.run(seconds: 2)
        b.run(seconds: 2)
        #expect(fingerprint(a) == fingerprint(b))
        #expect(a.screen == b.screen)
    }

    /// The same with the other peripherals: the Tube's Second Processor
    /// running, RAM cartridges, a ROMBox's RAM, the joystick interface.
    @Test func restoredPeripheralsContinueExactly() throws {
        let configure: (inout Electron.Configuration) -> Void = {
            $0.plus1 = true
            $0.cartridges = [.tube(hostROM: nil), .batteryBackedRAM(contents: nil)]
            $0.romBox = [ROMBox.Socket(ramAt: 6)]
            $0.joystickInterface = .firstByte
        }
        let a = bootedElectron(configure)
        a.setJoystick(0, x: 1, y: 0, fire: true)
        _ = a.call(Electron.paged(6, [0xA9, 0x77, 0x8D, 0x00, 0x90]))
        a.type("10 PRINT ?&FCC0\n20 GOTO 10\nRUN\n")
        a.run(seconds: 1.3)
        let saved = try SaveStateFile(data: SaveStateFile(a).data())
        let b = try saved.makeMachine()
        #expect(fingerprint(a) == fingerprint(b))
        let tubeA = try #require(a.plus1?.slots[0] as? TubeCartridge)
        let tubeB = try #require(b.plus1?.slots[0] as? TubeCartridge)
        a.run(seconds: 1)
        b.run(seconds: 1)
        #expect(fingerprint(a) == fingerprint(b))
        #expect(tubeA.parasite.cpu.snapshot.pc == tubeB.parasite.cpu.snapshot.pc)
        #expect(tubeA.tube == tubeB.tube)
    }

    @Test func saveStateFileRoundTrips() throws {
        let a = bootedElectron { $0.plus3 = .adfsAndDFS }
        a.insertDisc(try Disc.fromImage(testResource("discs/bcdtest.ssd"), named: "bcdtest.ssd"))
        a.typeAndWait("*DISC\n10 PRINT \"SAVED\"\n")
        let file = try SaveStateFile(data: SaveStateFile(a).data())
        let b = try file.makeMachine()
        #expect(fingerprint(a) == fingerprint(b))
        b.typeAndWait("*CAT\nRUN\n")
        #expect(b.screen.contains("BCDTEST"))
        #expect(b.screen.contains("SAVED"))
    }

    @Test func tapeIsSaved() throws {
        let a = bootedElectron()
        a.insertTape(try UEF.tape(testResource("tapes/pugwash.uef")))
        a.type("CHAIN\"\"\n")
        a.run(seconds: 8)
        let b = try SaveStateFile(data: SaveStateFile(a).data()).makeMachine()
        a.run(seconds: 22)
        b.run(seconds: 22)
        #expect(b.screen.contains("Pugwash Tune"))
        #expect(fingerprint(a) == fingerprint(b))
    }

    /// Rewinding replays to exactly the state the machine was in, keys
    /// pressed live included.
    @Test func rewindReturnsToEarlierState() throws {
        let m = bootedElectron()
        m.enableRewind(seconds: 10, interval: 0.25)
        m.run(seconds: 0.3)
        // Keys pressed live (recorded as inputs, not keyframes).
        for key: ElkKey in [.a, .b, .c] {
            m.setKey(key, down: true)
            m.run(seconds: 0.05)
            m.setKey(key, down: false)
            m.run(seconds: 0.05)
        }
        let target = m.cycles
        let expected = fingerprint(m)
        m.run(seconds: 1.1)
        m.setKey(.d, down: true)
        m.run(seconds: 0.1)
        #expect(fingerprint(m) != expected)

        try m.rewinder!.seek(to: target)
        #expect(m.cycles == target)
        #expect(fingerprint(m) == expected)
        m.setKey(.d, down: false)
        m.typeAndWait("\n")
        #expect(m.screen.contains("abc") || m.screen.contains("ABC"), "\(m.screenText())")
    }
}
