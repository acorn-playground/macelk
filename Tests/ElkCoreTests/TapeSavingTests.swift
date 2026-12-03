import Foundation
import Testing
@testable import ElkCore
import ElkROMs

@Suite struct TapeSavingTests {
    /// A program SAVEd to tape, recorded as a UEF, LOADs into another
    /// Electron.
    @Test func savesAndLoadsBack() throws {
        let a = bootedElectron()
        let recorder = TapeRecorder()
        a.tapeRecorder = recorder
        a.typeAndWait("10 PRINT \"FROM TAPE\"\n20 PRINT 6*7\n")
        // SAVE asks for RECORD then RETURN.
        a.typeAndWait("SAVE \"PROG\"\n")
        #expect(a.screen.contains("RECORD then RETURN"), "\(a.screenText())")
        a.typeAndWait("\n", maxSeconds: 60)
        #expect(recorder.byteCount > 0)
        let uef = recorder.uef()

        let b = bootedElectron()
        b.insertTape(try UEF.tape(uef))
        b.typeAndWait("LOAD \"PROG\"\n", maxSeconds: 60)
        b.typeAndWait("RUN\n")
        #expect(b.screen.contains("FROM TAPE"), "\(b.screenText())")
        #expect(b.screen.contains("        42"))
    }
}
