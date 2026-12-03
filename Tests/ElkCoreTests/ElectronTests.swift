import Foundation
import Testing
@testable import ElkCore
import ElkROMs

/// An Electron, started up to the BASIC prompt.
func bootedElectron(_ configure: (inout Electron.Configuration) -> Void = { _ in }) -> Electron {
    var configuration = Electron.Configuration(roms: ElkROMs.all)
    configure(&configuration)
    let machine = Electron(configuration: configuration)
    #expect(machine.runUntilIdle(maxSeconds: 10), "didn't start")
    return machine
}

extension Electron {
    /// Types `text`, then waits for the machine to be idle again.
    func typeAndWait(_ text: String, maxSeconds: Double = 20) {
        type(text)
        runUntilIdle(maxSeconds: maxSeconds)
    }

    var screen: String { screenText().joined(separator: "\n") }
}

@Suite struct ElectronTests {
    @Test func bootsToBASIC() {
        let machine = bootedElectron()
        let text = machine.screenText()
        #expect(text.contains { $0.hasPrefix("Acorn Electron") })
        #expect(text.contains("BASIC"))
        #expect(text.contains(">"))
    }

    @Test func runsBASIC() {
        let machine = bootedElectron()
        machine.typeAndWait("PRINT 6*7\n")
        #expect(machine.screenText().contains("        42"))
    }

    @Test func typesLowerCaseWithCapsLockOn() {
        let machine = bootedElectron()
        #expect(machine.ula.capsLockLight)
        machine.typeAndWait("PRINT \"aBc\"\n")
        #expect(machine.screenText().contains("aBc"))
    }

    @Test func pastes() {
        let machine = bootedElectron()
        machine.paste("10 PRINT \"PASTED\"\nRUN\n")
        while machine.isPasting { machine.run(seconds: 0.1) }
        machine.runUntilIdle()
        #expect(machine.screenText().contains("PASTED"))
    }

    /// Every mode's text is readable (so the ULA's addressing, the OS's
    /// VDU variables and the font are where we think).
    @Test(arguments: 0...6) func readsTextInEveryMode(mode: Int) {
        let machine = bootedElectron()
        machine.typeAndWait("MODE \(mode)\nPRINT \"MODE\";\(mode)\n")
        #expect(machine.ula.screenMode == UInt8(mode))
        #expect(machine.screenText().contains("MODE\(mode)"))
    }

    /// The TV shows the screen: in Mode 1, colour 1 is red, 2 yellow.
    @Test func showsColours() {
        let machine = bootedElectron()
        let tv = TVOutput()
        machine.tv = tv
        machine.typeAndWait("MODE 1\nCOLOUR 1:PRINT \"RRRR\";:COLOUR 2:PRINT \"YYYY\"\n")
        machine.run(seconds: 0.1)
        let pixels = Set(tv.lastFrame)
        #expect(pixels.contains(0xFF0000))
        #expect(pixels.contains(0xFFFF00))
        #expect(pixels.contains(0xFFFFFF))
    }

    /// Mode 2's 16 colours: 8 to 15 flash between the colour and its
    /// complement, so a steady picture uses 0 to 7.
    @Test func mode2HasEightSteadyColours() {
        let machine = bootedElectron()
        let tv = TVOutput()
        machine.tv = tv
        machine.typeAndWait("MODE 2\nFOR C%=1 TO 7:COLOUR C%:PRINT \"XX\";:NEXT\n")
        machine.run(seconds: 0.1)
        let pixels = Set(tv.lastFrame)
        for colour: UInt32 in [0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF] {
            #expect(pixels.contains(colour), "missing \(String(colour, radix: 16))")
        }
    }

    /// The ULA's interrupts arrive at 50Hz: TIME counts centiseconds from
    /// the RTC interrupt.
    @Test func timeCountsCentiseconds() {
        let machine = bootedElectron()
        // From RETURN after TIME=0 to RETURN after PRINT TIME.
        machine.type("TIME=0\n")
        while machine.isTyping { machine.run(cycles: 1000) }
        let start = machine.cycles
        machine.run(seconds: 2)
        machine.type("PRINT TIME\n")
        while machine.isTyping { machine.run(cycles: 1000) }
        let elapsed = Double(machine.cycles - start) / 2_000_000
        #expect(machine.runUntilIdle(maxSeconds: 5))
        let line = machine.screenText().last { !$0.isEmpty && !$0.hasPrefix(">") }
        let time = Double(line?.trimmingCharacters(in: .whitespaces) ?? "") ?? -1
        #expect(abs(time / 100 - elapsed) < 0.1, "TIME \(time) after \(elapsed)s")
    }

    /// RAM in Mode 6 (40 columns) runs at 1MHz; in Mode 0 the CPU also
    /// waits while the ULA fetches pixels. So a loop is fastest in Mode 6.
    @Test func modesSlowTheCPU() {
        func loopTime(mode: Int) -> Int {
            let machine = bootedElectron()
            machine.typeAndWait("MODE \(mode)\nT%=TIME:FOR I%=1 TO 2000:NEXT:PRINT TIME-T%\n")
            let line = machine.screenText().last { !$0.isEmpty && !$0.hasPrefix(">") } ?? ""
            return Int(line.trimmingCharacters(in: .whitespaces)) ?? -1
        }
        let mode6 = loopTime(mode: 6)
        let mode0 = loopTime(mode: 0)
        #expect(mode6 > 0)
        #expect(mode0 > mode6, "Mode 0 \(mode0)cs, Mode 6 \(mode6)cs")
    }

    @Test func loadsFromTape() throws {
        let machine = bootedElectron()
        machine.insertTape(try UEF.tape(testResource("tapes/pugwash.uef")))
        machine.type("CHAIN\"\"\n")
        machine.run(seconds: 30)
        #expect(machine.screen.contains("Pugwash Tune"))
    }

    /// The tone: the OS's pitch 53 is middle C (261.6Hz). The Electron's
    /// counter (1MHz / 32(S+1)) can't hit it exactly: OS 1.00 sets 116,
    /// 267Hz, so allow 3%.
    @Test func soundPitch() {
        let machine = bootedElectron()
        machine.type("SOUND 1,-15,53,40\n")
        var counter: UInt8?
        for _ in 0..<40 {
            machine.run(seconds: 0.05)
            if machine.ula.commsMode == .sound {
                counter = machine.ula.counter
                break
            }
        }
        let value = try? #require(counter)
        let hertz = 1_000_000 / (32 * (Double(value ?? 0) + 1))
        #expect(abs(hertz - 261.6) < 261.6 * 0.03, "counter \(value ?? 0) gives \(hertz)Hz")
    }

    @Test func breakResets() {
        let machine = bootedElectron()
        machine.typeAndWait("10 PRINT\n")
        machine.pressBreak()
        machine.runUntilIdle()
        // BREAK starts BASIC afresh; OLD recovers the program.
        machine.typeAndWait("LIST\n")
        #expect(!machine.screenText().contains("   10 PRINT"))
        machine.typeAndWait("OLD\nLIST\n")
        #expect(machine.screenText().contains("   10 PRINT"))
    }
}

@Suite struct ExpansionTests {
    @Test func plus1() {
        let machine = bootedElectron { $0.plus1 = true }
        machine.typeAndWait("*HELP\n")
        #expect(machine.screen.contains("Expansion 1.00"))
    }

    @Test func plus1Joystick() {
        let machine = bootedElectron { $0.plus1 = true }
        // Left and down: high X, low Y.
        machine.setJoystick(0, x: -1, y: -1, fire: true)
        machine.typeAndWait("PRINT ADVAL(1) DIV 256;\",\";ADVAL(2) DIV 256;\",\";ADVAL(0) AND 3\n")
        #expect(machine.screen.contains("255,0,1"), "\(machine.screenText())")
    }

    @Test func plus3ADFS() {
        let machine = bootedElectron { $0.plus3 = .adfs }
        #expect(machine.screen.contains("Acorn ADFS"))
        machine.insertDisc(try? Disc.fromImage(BlankDisc.adfsM.image(title: "Test"), format: BlankDisc.adfsM.format))
        machine.typeAndWait("10 PRINT \"SAVED ON ADFS\"\nSAVE \"PROG\"\nNEW\nLOAD \"PROG\"\nRUN\n*CAT\n", maxSeconds: 30)
        #expect(machine.screen.contains("SAVED ON ADFS"), "\(machine.screenText())")
        #expect(machine.screen.contains("PROG"))
    }

    @Test func plus3DFS() throws {
        // ADFS is in the higher page, so it takes the boot; DFS is there.
        let machine = bootedElectron { $0.plus3 = .adfsAndDFS }
        machine.typeAndWait("*HELP\n")
        #expect(machine.screen.contains("DFS 2.20"))
        machine.insertDisc(try Disc.fromImage(testResource("discs/bcdtest.ssd"), named: "bcdtest.ssd"))
        machine.typeAndWait("*DISC\n*CAT\n", maxSeconds: 20)
        #expect(machine.screen.contains("BCDTEST"))
    }

    @Test func soundExpansion() {
        let machine = bootedElectron {
            $0.plus1 = true
            $0.cartridges[0] = .soundExpansion
        }
        machine.typeAndWait("*HELP\n")
        #expect(machine.screen.contains("Sound Expansion"), "\(machine.screenText())")
    }

    /// The memory upgrades: the machine still works, and BASIC runs
    /// faster in Mode 0 (stock: about 100cs; upgraded: about 35cs).
    @Test(arguments: Electron.MemoryUpgrade.allCases) func memoryUpgrades(_ upgrade: Electron.MemoryUpgrade) {
        let machine = bootedElectron { $0.memory = upgrade }
        machine.typeAndWait("MODE 0\nT%=TIME:FOR I%=1 TO 2000:NEXT:PRINT \"T=\";TIME-T%\n")
        let line = machine.screenText().last { $0.hasPrefix("T=") } ?? ""
        let time = Int(line.dropFirst(2)) ?? -1
        #expect(time > 0, "\(machine.screenText())")
        if upgrade == .none {
            #expect(time > 80)
        } else {
            #expect(time < 50)
        }
    }
}
