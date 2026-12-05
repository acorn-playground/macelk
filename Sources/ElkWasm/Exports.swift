// The ElkWasm ABI: flat C functions over opaque machine handles, exported
// from the WebAssembly module (and callable from Swift, so native tests run
// the very same code). web/src/elk-wasm.ts wraps it for JavaScript. After
// MacBeeb's BeebWasm, with the same conventions:
//
// - Functions that can fail return an Int32: 0 (or a non-negative result)
//   for success, or a negative `ElkStatus`, with a message from
//   elk_error_ptr/elk_error_len.
// - Bytes passed in are copied before the call returns; the caller frees
//   its buffer (elk_alloc/elk_free give it one in linear memory).
// - Bytes passed out go in the result buffer: the call returns their length
//   and elk_result_ptr says where they are, until the next call that
//   produces a result.
// - elk_video_frame's pointer stays valid until the machine is released.
// - Nothing traps on bad input: handles, lengths, kinds and formats are
//   checked.

import ElkCore
#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

enum ElkStatus: Int32 {
    case ok = 0
    case invalidHandle = -1
    case invalidArgument = -2
    /// The machine hasn't been powered on (it needs its OS and BASIC first).
    case notReady = -3
    /// A ROM, tape, disc image or save state that isn't one.
    case badData = -4
    case unsupported = -5
    case limitReached = -6
}

/// The ABI's version: changes when a function changes meaning.
let elkABIVersion: Int32 = 1

enum Limits {
    static let machines = 8
    static let romBytes = 0x4000
    static let tapeBytes = 8 << 20
    static let discBytes = 1 << 20
    static let stateBytes = 32 << 20
    static let textBytes = 64 << 10
    /// 10 seconds of the Electron's time per call.
    static let runCycles: Int32 = 20_000_000
}

nonisolated(unsafe) var machines: [Int32: WasmMachine] = [:]
nonisolated(unsafe) var nextHandle: Int32 = 0
private nonisolated(unsafe) var errorMessage = ResultBuffer()
nonisolated(unsafe) var result = ResultBuffer()

/// Bytes for the host to read: the last result, or the last error's
/// message.
struct ResultBuffer {
    private(set) var pointer = UnsafeMutableRawPointer.allocate(byteCount: 1, alignment: 8)
    private(set) var count = 0
    private var capacity = 1

    mutating func set<C: Collection<UInt8>>(_ bytes: C) {
        if bytes.count > capacity {
            pointer.deallocate()
            capacity = bytes.count
            pointer = .allocate(byteCount: capacity, alignment: 8)
        }
        count = bytes.count
        UnsafeMutableRawBufferPointer(start: pointer, count: count).copyBytes(from: bytes)
    }
}

func fail(_ status: ElkStatus, _ message: String) -> Int32 {
    errorMessage.set(Array(message.utf8))
    return status.rawValue
}

/// `body` on the powered-on machine, or the error status.
func withRunning(_ handle: Int32, _ body: (WasmMachine, Electron) -> Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard let machine = m.machine else { return fail(.notReady, "machine \(handle) isn't powered on") }
    return body(m, machine)
}

/// Copies `count` bytes from the caller, checking the pointer and size.
func bytes(_ pointer: UnsafeRawPointer?, _ count: Int32, limit: Int) -> [UInt8]? {
    guard count >= 0, Int(count) <= limit, count == 0 || pointer != nil else { return nil }
    guard let pointer, count > 0 else { return [] }
    return [UInt8](UnsafeRawBufferPointer(start: pointer, count: Int(count)))
}

private let memoryUpgrades: [Electron.MemoryUpgrade] = [.none, .turbo, .masterRAMBoardTurbo, .masterRAMBoardShadow]
private let discFormats: [Disc.ImageFormat] = [.ssd, .dsd, .adf, .adl]

// MARK: Module

@_expose(wasm, "elk_abi_version")
@_cdecl("elk_abi_version")
public func elk_abi_version() -> Int32 { elkABIVersion }

/// Linear memory for the host to pass bytes in: `size` bytes, or null.
@_expose(wasm, "elk_alloc")
@_cdecl("elk_alloc")
public func elk_alloc(_ size: Int32) -> UnsafeMutableRawPointer? {
    guard size > 0 else { return nil }
    return .allocate(byteCount: Int(size), alignment: 16)
}

@_expose(wasm, "elk_free")
@_cdecl("elk_free")
public func elk_free(_ pointer: UnsafeMutableRawPointer?) {
    pointer?.deallocate()
}

/// The last error's message (UTF-8), and its length.
@_expose(wasm, "elk_error_ptr")
@_cdecl("elk_error_ptr")
public func elk_error_ptr() -> UnsafeRawPointer? { UnsafeRawPointer(errorMessage.pointer) }

@_expose(wasm, "elk_error_len")
@_cdecl("elk_error_len")
public func elk_error_len() -> Int32 { Int32(errorMessage.count) }

/// Where the last result's bytes are.
@_expose(wasm, "elk_result_ptr")
@_cdecl("elk_result_ptr")
public func elk_result_ptr() -> UnsafeRawPointer? { UnsafeRawPointer(result.pointer) }

// MARK: Machines

/// A new Electron, without ROMs: give it its OS and BASIC (and the
/// expansions' ROMs) with elk_set_rom, then elk_power_on. Returns its
/// handle (positive).
@_expose(wasm, "elk_create")
@_cdecl("elk_create")
public func elk_create() -> Int32 {
    guard machines.count < Limits.machines else { return fail(.limitReached, "at most \(Limits.machines) machines") }
    repeat {
        nextHandle = nextHandle == Int32.max ? 1 : nextHandle + 1
    } while machines[nextHandle] != nil
    machines[nextHandle] = WasmMachine()
    return nextHandle
}

@_expose(wasm, "elk_release")
@_cdecl("elk_release")
public func elk_release(_ handle: Int32) -> Int32 {
    guard machines.removeValue(forKey: handle) != nil else { return fail(.invalidHandle, "no machine \(handle)") }
    return 0
}

/// Puts a ROM in the configuration: `which` 0 the OS, 1 BASIC, 2 the Plus
/// 1's, 3 the Plus 3's ADFS, 4 ACP's DFS, 5 the Master RAM Board's OS, 6 the
/// Sound Expansion's, 7 the Tube's client (an empty ROM removes it). The OS
/// and BASIC must be 16K. A machine that's on is power cycled.
@_expose(wasm, "elk_set_rom")
@_cdecl("elk_set_rom")
public func elk_set_rom(_ handle: Int32, _ which: Int32, _ pointer: UnsafeRawPointer?, _ count: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard let rom = bytes(pointer, count, limit: Limits.romBytes) else { return fail(.badData, "a ROM is at most 16K") }
    let optional = rom.isEmpty ? nil : rom
    switch which {
    case 0, 1:
        guard rom.count == Limits.romBytes else { return fail(.badData, "the OS and BASIC must be 16K") }
        if which == 0 { m.configuration.roms.os = rom } else { m.configuration.roms.basic = rom }
    case 2: m.configuration.roms.plus1 = optional
    case 3: m.configuration.roms.adfs = optional
    case 4: m.configuration.roms.dfs = optional
    case 5: m.configuration.roms.mrbOS = optional
    case 6: m.configuration.roms.soundExpansion = optional
    case 7: m.configuration.roms.tubeClient = optional
    default: return fail(.invalidArgument, "no ROM \(which)")
    }
    if m.machine != nil { m.powerOn() }
    return 0
}

/// What's fitted: `memory` 0 none, 1 a Turbo board, 2 the Master RAM Board
/// in Turbo mode, 3 in 64K (shadow) mode; `plus1` 0 or 1; `plus3` 0 none, 1
/// with ADFS, 2 with ADFS and ACP's DFS. A machine that's on is power
/// cycled (tape and discs stay in, as far as there are drives for them).
@_expose(wasm, "elk_configure")
@_cdecl("elk_configure")
public func elk_configure(_ handle: Int32, _ memory: Int32, _ plus1: Int32, _ plus3: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard memoryUpgrades.indices.contains(Int(memory)) else { return fail(.invalidArgument, "no memory upgrade \(memory)") }
    guard (0...1).contains(plus1), (0...2).contains(plus3) else { return fail(.invalidArgument, "plus1 0-1, plus3 0-2") }
    m.configuration.memory = memoryUpgrades[Int(memory)]
    m.configuration.plus1 = plus1 == 1
    m.configuration.plus3 = plus3 == 0 ? nil : plus3 == 1 ? .adfs : .adfsAndDFS
    if m.machine != nil { m.powerOn() }
    return 0
}

/// Switches on (or power cycles) the machine. The tape and discs stay in.
@_expose(wasm, "elk_power_on")
@_cdecl("elk_power_on")
public func elk_power_on(_ handle: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    let roms = m.configuration.roms
    guard roms.os.count == Limits.romBytes, roms.basic.count == Limits.romBytes else {
        return fail(.notReady, "no OS or BASIC ROM")
    }
    guard !m.configuration.plus1 || roms.plus1 != nil else { return fail(.notReady, "the Plus 1 needs its ROM") }
    guard m.configuration.plus3 == nil || roms.adfs != nil else { return fail(.notReady, "the Plus 3 needs ADFS") }
    guard m.configuration.plus3 != .adfsAndDFS || roms.dfs != nil else { return fail(.notReady, "no DFS ROM") }
    m.powerOn()
    return 0
}

/// 0: power cycle; 1: Break; 2: Shift-Break (boots the disc).
@_expose(wasm, "elk_reset")
@_cdecl("elk_reset")
public func elk_reset(_ handle: Int32, _ kind: Int32) -> Int32 {
    withRunning(handle) { m, machine in
        switch kind {
        case 0: m.powerOn()
        case 1: machine.pressBreak()
        case 2: machine.shiftBreak()
        default: return fail(.invalidArgument, "no reset \(kind)")
        }
        return 0
    }
}

// MARK: Running

/// Runs up to `cycles` 2MHz cycles (at most 20,000,000). Returns how many
/// ran.
@_expose(wasm, "elk_run")
@_cdecl("elk_run")
public func elk_run(_ handle: Int32, _ cycles: Int32) -> Int32 {
    guard (0...Limits.runCycles).contains(cycles) else {
        return fail(.invalidArgument, "run 0-\(Limits.runCycles) cycles")
    }
    return withRunning(handle) { _, machine in Int32(machine.run(cycles: Int(cycles))) }
}

/// 2MHz cycles since power on (exact to 2^53).
@_expose(wasm, "elk_cycles")
@_cdecl("elk_cycles")
public func elk_cycles(_ handle: Int32) -> Double {
    machines[handle]?.machine.map { Double($0.cycles) } ?? -1
}

/// Bits: 1 on, 2 stopped by the debugger, 4 Caps Lock light, 8 cassette
/// motor, 16 disc drive light. Or a negative status.
@_expose(wasm, "elk_status")
@_cdecl("elk_status")
public func elk_status(_ handle: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard let machine = m.machine else { return 0 }
    let lights = machine.lights
    var status: Int32 = 1
    if machine.isStoppedByDebugger { status |= 2 }
    if lights.capsLock { status |= 4 }
    if lights.cassetteMotor { status |= 8 }
    if lights.disc { status |= 16 }
    return status
}

// MARK: Input

/// Presses (`down` 1) or releases (0) the key at `code` in the keyboard
/// matrix: bit << 4 | column (columns 0-13, bits 0-3), as ElkKey has it;
/// 0x7F is Break. It happens at the current cycle, before the next elk_run.
@_expose(wasm, "elk_set_key")
@_cdecl("elk_set_key")
public func elk_set_key(_ handle: Int32, _ code: Int32, _ down: Int32) -> Int32 {
    guard code == 0x7F || ((0..<0x40).contains(code) && code & 0x0F <= 13) else {
        return fail(.invalidArgument, "no key \(code)")
    }
    return withRunning(handle) { _, machine in
        machine.setKey(ElkKey(rawValue: UInt8(code)), down: down != 0)
        return 0
    }
}

@_expose(wasm, "elk_release_all_keys")
@_cdecl("elk_release_all_keys")
public func elk_release_all_keys(_ handle: Int32) -> Int32 {
    withRunning(handle) { _, machine in
        machine.releaseAllKeys()
        return 0
    }
}

/// Types UTF-8 text through the keyboard, a key at a time from now, as
/// the machine runs ("\n" is Return).
@_expose(wasm, "elk_type")
@_cdecl("elk_type")
public func elk_type(_ handle: Int32, _ pointer: UnsafeRawPointer?, _ count: Int32) -> Int32 {
    guard let text = bytes(pointer, count, limit: Limits.textBytes) else { return fail(.invalidArgument, "text too long") }
    return withRunning(handle) { _, machine in
        machine.type(String(decoding: text, as: UTF8.self))
        return 0
    }
}

/// 1 while typed text is still going in.
@_expose(wasm, "elk_is_typing")
@_cdecl("elk_is_typing")
public func elk_is_typing(_ handle: Int32) -> Int32 {
    withRunning(handle) { _, machine in machine.isTyping ? 1 : 0 }
}

/// Joystick 0 or 1 (the Plus 1's): `x` and `y` from -1 (left, down) to 1
/// (right, up), and the fire button. It stays as set, through power
/// cycles, until set again.
@_expose(wasm, "elk_set_joystick")
@_cdecl("elk_set_joystick")
public func elk_set_joystick(_ handle: Int32, _ index: Int32, _ x: Double, _ y: Double, _ fire: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard index == 0 || index == 1 else { return fail(.invalidArgument, "no joystick \(index)") }
    guard x.isFinite, y.isFinite else { return fail(.invalidArgument, "not a position") }
    let stick = (x: max(-1, min(1, x)), y: max(-1, min(1, y)), fire: fire != 0)
    m.joysticks[Int(index)] = stick
    m.machine?.setJoystick(Int(index), x: stick.x, y: stick.y, fire: stick.fire)
    return 0
}

// MARK: Tape

/// Puts a tape in the cassette recorder: `format` 0 UEF, 1 CSW.
@_expose(wasm, "elk_insert_tape")
@_cdecl("elk_insert_tape")
public func elk_insert_tape(_ handle: Int32, _ format: Int32, _ pointer: UnsafeRawPointer?, _ count: Int32) -> Int32 {
    guard (0...1).contains(format) else { return fail(.unsupported, "no tape format \(format)") }
    guard let file = bytes(pointer, count, limit: Limits.tapeBytes) else { return fail(.badData, "the tape is too big") }
    return withRunning(handle) { _, machine in
        do {
            machine.insertTape(format == 0 ? try UEF.tape(file) : try CSW.tape(file))
            return 0
        } catch {
            return fail(.badData, "not a \(format == 0 ? "UEF" : "CSW") tape: \(error)")
        }
    }
}

@_expose(wasm, "elk_eject_tape")
@_cdecl("elk_eject_tape")
public func elk_eject_tape(_ handle: Int32) -> Int32 {
    withRunning(handle) { _, machine in
        machine.insertTape(nil)
        return 0
    }
}

@_expose(wasm, "elk_rewind_tape")
@_cdecl("elk_rewind_tape")
public func elk_rewind_tape(_ handle: Int32) -> Int32 {
    withRunning(handle) { _, machine in
        machine.rewindTape()
        return 0
    }
}

/// How far through the tape it is, in seconds (-1 if there's none).
@_expose(wasm, "elk_tape_elapsed")
@_cdecl("elk_tape_elapsed")
public func elk_tape_elapsed(_ handle: Int32) -> Double {
    machines[handle]?.machine?.tape?.elapsed ?? -1
}

/// The tape's length, in seconds (-1 if there's none).
@_expose(wasm, "elk_tape_duration")
@_cdecl("elk_tape_duration")
public func elk_tape_duration(_ handle: Int32) -> Double {
    machines[handle]?.machine?.tape?.duration ?? -1
}

// MARK: Discs

/// Puts a disc image in drive 0 or 1 (it needs a Plus 3). `format`: 0
/// .ssd, 1 .dsd (both need ACP's DFS), 2 .adf, 3 .adl.
@_expose(wasm, "elk_insert_disc")
@_cdecl("elk_insert_disc")
public func elk_insert_disc(_ handle: Int32, _ drive: Int32, _ format: Int32, _ pointer: UnsafeRawPointer?,
                            _ count: Int32) -> Int32 {
    guard (0...1).contains(drive) else { return fail(.invalidArgument, "no drive \(drive)") }
    guard discFormats.indices.contains(Int(format)) else { return fail(.unsupported, "no disc format \(format)") }
    guard let image = bytes(pointer, count, limit: Limits.discBytes) else { return fail(.badData, "disc image too big") }
    return withRunning(handle) { _, machine in
        guard Int(drive) < machine.drives.count else { return fail(.notReady, "there's no drive \(drive): fit a Plus 3") }
        do {
            machine.insertDisc(try Disc.fromImage(image, format: discFormats[Int(format)]), drive: Int(drive))
            return 0
        } catch {
            return fail(.badData, "not a .\(discFormats[Int(format)].rawValue) image: \(error)")
        }
    }
}

@_expose(wasm, "elk_eject_disc")
@_cdecl("elk_eject_disc")
public func elk_eject_disc(_ handle: Int32, _ drive: Int32) -> Int32 {
    guard (0...1).contains(drive) else { return fail(.invalidArgument, "no drive \(drive)") }
    return withRunning(handle) { _, machine in
        machine.insertDisc(nil, drive: Int(drive))
        return 0
    }
}

/// The disc in a drive, with anything the Electron wrote to it, as an
/// image in the result buffer. Returns its length.
@_expose(wasm, "elk_export_disc")
@_cdecl("elk_export_disc")
public func elk_export_disc(_ handle: Int32, _ drive: Int32, _ format: Int32) -> Int32 {
    guard (0...1).contains(drive) else { return fail(.invalidArgument, "no drive \(drive)") }
    guard discFormats.indices.contains(Int(format)) else { return fail(.unsupported, "no disc format \(format)") }
    return withRunning(handle) { _, machine in
        guard Int(drive) < machine.drives.count, let disc = machine.drives[Int(drive)].disc else {
            return fail(.invalidArgument, "drive \(drive) is empty")
        }
        do {
            let image = try disc.toImage(discFormats[Int(format)])
            result.set(image)
            return Int32(image.count)
        } catch {
            return fail(.unsupported, "the disc won't make a .\(discFormats[Int(format)].rawValue) image: \(error)")
        }
    }
}

// MARK: Video

@_expose(wasm, "elk_video_width")
@_cdecl("elk_video_width")
public func elk_video_width() -> Int32 { Int32(TVOutput.width) }

@_expose(wasm, "elk_video_height")
@_cdecl("elk_video_height")
public func elk_video_height() -> Int32 { Int32(TVOutput.height) }

/// Complete frames so far (one per vertical retrace).
@_expose(wasm, "elk_video_frame_count")
@_cdecl("elk_video_frame_count")
public func elk_video_frame_count(_ handle: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    return Int32(truncatingIfNeeded: m.tv.frameCount & 0x7FFF_FFFF)
}

/// The last complete frame: width x height RGBA8 pixels (bytes R, G, B,
/// 255), rows top to bottom, no padding. The pointer is the machine's
/// own buffer: valid until it's released, rewritten by the next call.
@_expose(wasm, "elk_video_frame")
@_cdecl("elk_video_frame")
public func elk_video_frame(_ handle: Int32) -> UnsafeRawPointer? {
    guard let m = machines[handle] else {
        _ = fail(.invalidHandle, "no machine \(handle)")
        return nil
    }
    return UnsafeRawPointer(m.frameRGBA())
}

/// FNV-1a of the last frame's pixels, for comparing hosts.
@_expose(wasm, "elk_video_frame_hash")
@_cdecl("elk_video_frame_hash")
public func elk_video_frame_hash(_ handle: Int32) -> UInt32 {
    machines[handle]?.frameHash() ?? 0
}

/// The screen's text, UTF-8 lines separated by "\n", in the result
/// buffer. Returns its length.
@_expose(wasm, "elk_screen_text")
@_cdecl("elk_screen_text")
public func elk_screen_text(_ handle: Int32) -> Int32 {
    withRunning(handle) { _, machine in
        let text = Array(machine.screenText().joined(separator: "\n").utf8)
        result.set(text)
        return Int32(text.count)
    }
}

// MARK: Sound

/// Starts the machine making sound, mono, at `rate` samples a second
/// (8,000-192,000), for elk_audio_read to take; 0 stops it.
@_expose(wasm, "elk_audio_start")
@_cdecl("elk_audio_start")
public func elk_audio_start(_ handle: Int32, _ rate: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard rate == 0 || (8000...192_000).contains(rate) else { return fail(.invalidArgument, "a rate of 8,000-192,000") }
    m.setAudio(rate: rate == 0 ? nil : Int(rate))
    return 0
}

/// Takes up to `count` samples (32-bit floats, -1 to 1) made since the last
/// call, into `out`. Returns how many. Samples not taken within two
/// seconds are dropped.
@_expose(wasm, "elk_audio_read")
@_cdecl("elk_audio_read")
public func elk_audio_read(_ handle: Int32, _ out: UnsafeMutableRawPointer?, _ count: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard count >= 0, count == 0 || out != nil else { return fail(.invalidArgument, "no buffer") }
    guard let ring = m.audio?.ring, let out else { return 0 }
    let n = min(Int(count), ring.count)
    guard n > 0 else { return 0 }
    let buffer = UnsafeMutableBufferPointer(start: out.bindMemory(to: Float.self, capacity: n), count: n)
    return Int32(ring.read(into: buffer))
}

// MARK: Save states

/// The whole machine (its configuration and ROMs, tape, discs and every
/// device) as a save state, MacElk's .elkstate format uncompressed, in the
/// result buffer. Returns its length.
@_expose(wasm, "elk_save_state")
@_cdecl("elk_save_state")
public func elk_save_state(_ handle: Int32) -> Int32 {
    withRunning(handle) { _, machine in
        do {
            let data = try SaveStateFile(machine).portableData()
            guard data.count <= Limits.stateBytes else { return fail(.limitReached, "the state is too big") }
            result.set(data)
            return Int32(data.count)
        } catch {
            return fail(.unsupported, "couldn't save the state: \(error)")
        }
    }
}

/// Replaces the machine with the one in a save state (from elk_save_state;
/// the Mac app's are compressed, which this build can't read).
@_expose(wasm, "elk_restore_state")
@_cdecl("elk_restore_state")
public func elk_restore_state(_ handle: Int32, _ pointer: UnsafeRawPointer?, _ count: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    guard let data = bytes(pointer, count, limit: Limits.stateBytes) else { return fail(.badData, "the state is too big") }
    do {
        try m.restore(try SaveStateFile(data: Data(data)))
        return 0
    } catch {
        return fail(.badData, "not a save state this page can restore: \(error)")
    }
}

/// What the configuration has fitted (after elk_restore_state, say):
/// memory | plus1 << 4 | plus3 << 8, as elk_configure takes them.
@_expose(wasm, "elk_hardware")
@_cdecl("elk_hardware")
public func elk_hardware(_ handle: Int32) -> Int32 {
    guard let m = machines[handle] else { return fail(.invalidHandle, "no machine \(handle)") }
    let c = m.configuration
    let memory = Int32(memoryUpgrades.firstIndex(of: c.memory) ?? 0)
    let plus3: Int32 = c.plus3 == nil ? 0 : c.plus3 == .adfs ? 1 : 2
    return memory | (c.plus1 ? 1 : 0) << 4 | plus3 << 8
}
