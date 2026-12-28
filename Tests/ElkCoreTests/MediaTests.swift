import Foundation
import Testing
@testable import ElkCore

/// Discs and tapes are the machine's while they're in it: here they come
/// and go, and outlive it.
@Suite struct MediaTests {
    static func blank(_ title: String) throws -> Disc {
        try Disc.fromImage(BlankDisc.adfsM.image(title: title), format: .adf)
    }

    static func tape() throws -> Tape {
        try UEF.tape([UInt8](Data(contentsOf: testResources.appendingPathComponent("tapes/pugwash.uef"))))
    }

    @Test func discsOutliveTheirMachine() throws {
        let disc = try Self.blank("Kept")
        var writes = 0
        disc.onWritten = { writes += 1 }
        let before = try disc.toImage(.adf)
        do {
            let machine = bootedElectron { $0.plus3 = .adfs }
            machine.insertDisc(disc)
            #expect(machine.drives[0].disc === disc)
            machine.typeAndWait("*MOUNT\n")
            #expect(writes == 0)
            machine.typeAndWait("SAVE \"P\"\n")
            #expect(writes > 0)
        }
        #expect(try disc.toImage(.adf) != before)
        #expect(try DiscVolume(disc: disc).items(at: .init()).map(\.name) == ["P"])
    }

    @Test func discsMoveBetweenDrivesAndMachines() throws {
        let one = try Self.blank("One"), two = try Self.blank("Two")
        let a = bootedElectron { $0.plus3 = .adfs }
        a.insertDisc(one)
        a.insertDisc(two)
        #expect(a.drives[0].disc === two)
        #expect(try DiscVolume(disc: one).title() == "One")
        a.insertDisc(two, drive: 1)
        #expect(a.drives[0].disc == nil && a.drives[1].disc === two)
        a.insertDisc(two, drive: 1)
        #expect(try DiscVolume(disc: two).title() == "Two")

        let b = bootedElectron { $0.plus3 = .adfs }
        b.insertDisc(a.drives[1].disc)
        #expect(b.drives[0].disc === two)
        #expect(try DiscVolume(disc: #require(a.drives[1].disc)).title() == "Two")
        // There's nowhere to put it: it's still the caller's.
        let plain = bootedElectron()
        plain.insertDisc(one)
        #expect(plain.drives.isEmpty)
        #expect(try DiscVolume(disc: one).title() == "One")
    }

    @Test func goingBackTakesOutWhatWasntIn() throws {
        let machine = bootedElectron { $0.plus3 = .adfs }
        let empty = machine.snapshot()
        let disc = try Self.blank("Gone")
        machine.insertDisc(disc)
        machine.insertTape(try Self.tape())
        let full = machine.snapshot()
        try machine.restore(empty)
        #expect(machine.drives[0].disc == nil && machine.tape == nil)
        #expect(throws: Disc.Error.self) { try disc.toImage(.adf) }
        try machine.restore(full)
        #expect(try DiscVolume(disc: #require(machine.drives[0].disc)).title() == "Gone")
        #expect(machine.tape != nil)
    }

    @Test func tapesOutliveTheirMachine() throws {
        let tape = try Self.tape()
        let duration = tape.duration
        do {
            let a = bootedElectron()
            a.insertTape(tape)
            #expect(a.tape === tape)
            a.type("CHAIN \"\"\n")
            a.run(seconds: 5)
            let elapsed = tape.elapsed
            #expect(elapsed > 0)
            let b = bootedElectron()
            b.insertTape(a.tape)
            #expect(b.tape === tape && tape.elapsed == elapsed)
            #expect(a.tape?.elapsed == elapsed)
        }
        #expect(tape.duration == duration && tape.elapsed > 0)
        #expect(Tape(state: tape.state).elapsed == tape.elapsed)
    }
}
