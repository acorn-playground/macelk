import ElkCore
import ElkROMs
@testable import ElkWasm
import Foundation
import Testing

/// The ElkWasm ABI, called as the browser calls it (web/src/elk-wasm.ts):
/// ROMs passed in as bytes, results read from the result buffer.
@Suite(.serialized)
struct ElkWasmTests {
    static func withBytes<T>(_ bytes: [UInt8], _ body: (UnsafeRawPointer?, Int32) -> T) -> T {
        bytes.withUnsafeBytes { body($0.baseAddress, Int32($0.count)) }
    }

    static func resultText(_ length: Int32) -> String {
        String(decoding: UnsafeRawBufferPointer(start: elk_result_ptr(), count: Int(length)), as: UTF8.self)
    }

    static func errorText() -> String {
        String(decoding: UnsafeRawBufferPointer(start: elk_error_ptr(), count: Int(elk_error_len())), as: UTF8.self)
    }

    /// An Electron with the bundled ROMs, `plus3` 0-2, switched on and run to BASIC's prompt.
    static func makeMachine(plus1: Int32 = 0, plus3: Int32 = 0) -> Int32 {
        let h = elk_create()
        #expect(h > 0)
        #expect(elk_power_on(h) == ElkStatus.notReady.rawValue)
        let roms: [(Int32, ElkROMs.Image)] = [(0, .os100), (1, .basic2), (2, .plus1), (3, .adfs100), (4, .acpDFS220)]
        for (which, image) in roms {
            #expect(withBytes(ElkROMs.data(image)) { elk_set_rom(h, which, $0, $1) } == 0)
        }
        #expect(elk_configure(h, 0, plus1, plus3) == 0)
        #expect(elk_power_on(h) == 0, "\(errorText())")
        for _ in 0..<15 { _ = elk_run(h, 200_000) }
        return h
    }

    static func screen(_ h: Int32) -> String {
        resultText(elk_screen_text(h))
    }

    @Test func bootsTypesAndDraws() {
        let h = Self.makeMachine()
        defer { _ = elk_release(h) }
        #expect(Self.screen(h).contains("Acorn Electron"))
        #expect(elk_status(h) & 1 == 1)
        #expect(Self.withBytes(Array("PRINT 6*7\n".utf8)) { elk_type(h, $0, $1) } == 0)
        for _ in 0..<10 { _ = elk_run(h, 200_000) }
        #expect(elk_is_typing(h) == 0)
        #expect(Self.screen(h).contains("42"))
        #expect(elk_video_frame_count(h) > 0)
        #expect(elk_video_frame(h) != nil)
        #expect(elk_video_width() == 736 && elk_video_height() == 576)
    }

    @Test func checksItsInputs() {
        #expect(elk_run(9999, 10) == ElkStatus.invalidHandle.rawValue)
        let h = elk_create()
        defer { _ = elk_release(h) }
        #expect(elk_run(h, 10) == ElkStatus.notReady.rawValue)
        #expect(Self.withBytes([1, 2, 3]) { elk_set_rom(h, 0, $0, $1) } == ElkStatus.badData.rawValue)
        #expect(elk_set_rom(h, 9, nil, 0) == ElkStatus.invalidArgument.rawValue)
        #expect(elk_configure(h, 7, 0, 0) == ElkStatus.invalidArgument.rawValue)
        #expect(elk_set_key(h, 0x0E, 1) == ElkStatus.invalidArgument.rawValue)
    }

    @Test func loadsATape() throws {
        let h = Self.makeMachine()
        defer { _ = elk_release(h) }
        let tape = [UInt8](try Data(contentsOf: testResources.appendingPathComponent("tapes/pugwash.uef")))
        #expect(Self.withBytes(tape) { elk_insert_tape(h, 0, $0, $1) } == 0, "\(Self.errorText())")
        #expect(elk_tape_duration(h) > 0)
        #expect(Self.withBytes(Array("CHAIN \"\"\n".utf8)) { elk_type(h, $0, $1) } == 0)
        var sawMotor = false
        for _ in 0..<400 {
            _ = elk_run(h, 200_000)
            if elk_status(h) & 8 != 0 { sawMotor = true }
            if Self.screen(h).contains("Pugwash Tune") { break }
        }
        #expect(sawMotor)
        #expect(Self.screen(h).contains("Pugwash Tune"))
        #expect(elk_tape_elapsed(h) > 0)
    }

    @Test func discsNeedAPlus3AndStayThroughAPowerCycle() {
        let plain = Self.makeMachine()
        defer { _ = elk_release(plain) }
        let blank = [UInt8](repeating: 0, count: 200 * 1024)
        #expect(Self.withBytes(blank) { elk_insert_disc(plain, 0, 0, $0, $1) } == ElkStatus.notReady.rawValue)

        let h = Self.makeMachine(plus1: 1, plus3: 2)
        defer { _ = elk_release(h) }
        var ssd = [UInt8](repeating: 0, count: 200 * 1024)
        ssd[0x107] = 0x20  // 800 sectors
        ssd[0x106] = 0x03
        #expect(Self.withBytes(ssd) { elk_insert_disc(h, 0, 0, $0, $1) } == 0, "\(Self.errorText())")
        #expect(elk_reset(h, 0) == 0)
        #expect(elk_export_disc(h, 0, 0) > 0, "\(Self.errorText())")
    }

    @Test func savesAndRestoresState() {
        let h = Self.makeMachine()
        defer { _ = elk_release(h) }
        _ = Self.withBytes(Array("A%=1234\n".utf8)) { elk_type(h, $0, $1) }
        for _ in 0..<10 { _ = elk_run(h, 200_000) }
        let length = elk_save_state(h)
        #expect(length > 0, "\(Self.errorText())")
        let state = [UInt8](UnsafeRawBufferPointer(start: elk_result_ptr(), count: Int(length)))

        let other = Self.makeMachine()
        defer { _ = elk_release(other) }
        #expect(Self.withBytes(state) { elk_restore_state(other, $0, $1) } == 0, "\(Self.errorText())")
        _ = Self.withBytes(Array("PRINT A%\n".utf8)) { elk_type(other, $0, $1) }
        for _ in 0..<10 { _ = elk_run(other, 200_000) }
        #expect(Self.screen(other).contains("1234"))
    }

    @Test func makesSound() {
        let h = Self.makeMachine()
        defer { _ = elk_release(h) }
        #expect(elk_audio_start(h, 48_000) == 0)
        _ = Self.withBytes(Array("VDU 7\n".utf8)) { elk_type(h, $0, $1) }
        for _ in 0..<5 { _ = elk_run(h, 200_000) }
        var samples = [Float](repeating: 0, count: 48_000)
        let n = samples.withUnsafeMutableBytes { elk_audio_read(h, $0.baseAddress, 48_000) }
        #expect(n > 0)
        #expect(samples.prefix(Int(n)).contains { $0 != 0 })
    }
}
