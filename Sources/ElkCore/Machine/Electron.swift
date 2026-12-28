// The Acorn Electron: a 6502, the ULA, 32K of RAM, the OS and BASIC ROMs,
// and whatever is plugged into the expansion port.
//
// The machine itself is Rust (core/src/machine/electron.rs is this class's
// other half, and says how it works); this is how Swift sees it. A machine
// is used by one thread at a time.

import CElk
import Foundation

public final class Electron {
    let core: OpaquePointer
    public let configuration: Configuration

    public convenience init(configuration: Configuration) {
        let (core, error) = give(WireConfiguration(configuration)) { data, length in
            withError { elk_machine_new(data, length, now(), $0) }
        }
        guard let core else { preconditionFailure("the core can't read the configuration: \(error)") }
        self.init(core: core, configuration: configuration)
    }

    /// Takes on a machine the core has made.
    init(core: OpaquePointer, configuration: Configuration) {
        self.core = core
        self.configuration = configuration
        plus1 = configuration.plus1 && configuration.roms.plus1 != nil ? Plus1(configuration.cartridges) : nil
        firstBytePrinter = configuration.printerInterface == .firstByte ? FirstBytePrinter() : nil
        discs = Array(repeating: nil, count: Int(elk_machine_drive_count(core)))
        plus1?.machine = self
        firstBytePrinter?.machine = self
    }

    deinit {
        // Whoever still has a disc or the tape keeps it.
        for case (let drive, let disc?) in discs.enumerated() {
            disc.place = .own(elk_machine_insert_disc(core, nil, Int32(drive)))
        }
        if insertedTape != nil { insertTape(nil) }
        elk_machine_free(core)
    }

    // MARK: Hardware

    public var cpu: M6502 { M6502(machine: self) }
    public var ula: ElectronULA { ElectronULA(state: elk_machine_ula(core)) }
    public let plus1: Plus1?
    public let firstBytePrinter: FirstBytePrinter?

    /// Called (on the emulation thread) with a battery-backed store's number
    /// and its contents when they've changed, so they can be kept: the
    /// Plus 1 slot's number for ACP's Advanced Battery-backed RAM, 2 more
    /// for a Click.
    public var onBatteryRAMChange: ((Int, [UInt8]) -> Void)?

    /// The card in an SD cartridge.
    public var sdCardStorage: SDCardStorage? {
        didSet {
            // (The old card's let go of once the core has.)
            let card = sdCardStorage.map(SDCardContext.init)
            if let card {
                var callbacks = card.callbacks
                elk_machine_set_sd_card(core, &callbacks)
            } else {
                elk_machine_set_sd_card(core, nil)
            }
            sdCard = card
        }
    }
    private var sdCard: SDCardContext?

    /// Holds a Click cartridge's button down, or lets it go.
    public func setClickButton(_ down: Bool) {
        elk_machine_set_click_button(core, down)
    }

    // MARK: Time

    /// 2MHz cycles since power on.
    public var cycles: UInt64 { eventCycle ?? elk_machine_cycles(core) }
    /// While the host's being told of something, when it happened.
    private var eventCycle: UInt64?

    public func powerOn() {
        elk_machine_power_on(core)
    }

    /// BREAK: the CPU and the expansions are reset; the ULA and RAM aren't.
    public func reset() {
        elk_machine_reset(core)
    }

    /// Runs up to `count` 2MHz cycles, stopping early (on the exact cycle)
    /// if a watch fires. Returns the cycles run.
    @discardableResult
    public func run(cycles count: Int) -> Int {
        let ran = Int(elk_machine_run(core, UInt64(max(0, count))))
        tellHost()
        return ran
    }

    /// Runs for `seconds` of emulated time.
    public func run(seconds: Double) {
        run(cycles: Int(seconds * 2_000_000))
    }

    /// Runs one 2MHz cycle.
    public func step() {
        run(cycles: 1)
    }

    // MARK: Memory

    /// Reads memory as the CPU sees it, without side effects.
    public func peek(_ address: UInt16) -> UInt8 {
        elk_machine_peek(core, address)
    }

    public func poke(_ address: UInt16, _ value: UInt8) {
        elk_machine_poke(core, address, value)
    }

    /// Reads the RAM the ULA shows the screen from.
    public func peekScreen(_ address: UInt16) -> UInt8 {
        elk_machine_peek_screen(core, address)
    }

    // MARK: Video and sound

    public var tv: TVOutput? {
        didSet { elk_machine_set_tv(core, tv?.core) }
    }

    public func attachAudio(sampleRate: Int, ring: SampleRing) {
        elk_machine_attach_audio(core, Int32(sampleRate), ring.core)
    }

    public func detachAudio() {
        elk_machine_detach_audio(core)
    }

    /// The disc drives' noises (nil: silent), mixed in while audio is
    /// attached. Not saved: they don't change what the machine does.
    public var discDriveSounds: DiscDriveSounds? {
        didSet { elk_machine_set_drive_sounds(core, discDriveSounds?.handle.core) }
    }

    /// When set, every sample is written here too (for recording).
    public var recordingAudio: SampleRing? {
        didSet { elk_machine_set_recording_audio(core, recordingAudio?.core) }
    }

    /// Lights on the keyboard and the peripherals.
    public struct Lights: Sendable, Equatable {
        public var capsLock: Bool
        public var cassetteMotor: Bool
        public var disc: Bool

        public init(capsLock: Bool = false, cassetteMotor: Bool = false, disc: Bool = false) {
            self.capsLock = capsLock
            self.cassetteMotor = cassetteMotor
            self.disc = disc
        }
    }

    public var lights: Lights {
        let lights = elk_machine_lights(core)
        return Lights(capsLock: lights.caps_lock, cassetteMotor: lights.cassette_motor, disc: lights.disc)
    }

    /// Whether to keep the characters written through WRCHV in
    /// `capturedOutput`.
    public var captureOutput = false {
        didSet { elk_machine_set_capture_output(core, captureOutput) }
    }

    // MARK: Cassette

    /// The tape in the recorder, which is the machine's while it's there.
    /// (Once it's been asked for, or put in.)
    private var insertedTape: Tape?

    public var tape: Tape? {
        guard elk_machine_tape(core) != nil else { return nil }
        if insertedTape == nil { insertedTape = Tape(in: self) }
        return insertedTape
    }

    public func insertTape(_ newTape: Tape?) {
        let new = newTape?.give(to: self)
        let old = elk_machine_insert_tape(core, new)
        if let insertedTape {
            insertedTape.place = .own(old)
        } else if let old {
            elk_tape_free(old)
        }
        insertedTape = newTape
        newTape?.place = .machine(self)
    }

    /// Forgets a tape that's been given to another machine.
    func forgetTape() {
        insertedTape = nil
    }

    public func rewindTape() {
        elk_machine_rewind_tape(core)
    }

    /// Called when the cassette motor switches on or off.
    public var onCassetteMotor: ((Bool) -> Void)? {
        didSet { listen() }
    }

    /// Records what's saved to tape, while set.
    public var tapeRecorder: TapeRecorder? {
        didSet { elk_machine_set_tape_recorder(core, tapeRecorder?.core) }
    }

    // MARK: Discs

    /// The discs in the drives, which are the machine's while they're
    /// there. (Once they've been asked for, or put in.)
    private var discs: [Disc?]

    /// The disc drives, if there's a disc controller: the Plus 3's, or a
    /// disc cartridge's (the first, if there are two).
    public var drives: [DiscDrive] {
        discs.indices.map { DiscDrive(machine: self, id: $0) }
    }

    /// The disc controller, if there is one.
    public var diskController: WD1770? { discs.isEmpty ? nil : WD1770(drives: drives) }

    public func insertDisc(_ disc: Disc?, drive: Int = 0) {
        guard discs.indices.contains(drive) else { return }
        let new = disc?.give(to: self)
        let old = elk_machine_insert_disc(core, new, Int32(drive))
        let was = discs[drive]
        if let was {
            was.place = .own(old)
        } else if let old {
            elk_disc_free(old)
        }
        discs[drive] = disc
        disc?.place = .drive(self, drive)
        // (Taking it out can finish a write.)
        was?.tellWritten()
    }

    func disc(in drive: Int) -> Disc? {
        guard elk_machine_disc(core, Int32(drive)) != nil else { return nil }
        if discs[drive] == nil { discs[drive] = Disc(in: self, drive: drive) }
        return discs[drive]
    }

    /// Forgets a disc that's been given to another machine or drive.
    func forgetDisc(in drive: Int) {
        discs[drive] = nil
    }

    /// Catches up with the discs and the tape the core has, after going to
    /// another time: one that wasn't there then has gone.
    func mediaChanged() {
        for drive in discs.indices where elk_machine_disc(core, Int32(drive)) == nil {
            discs[drive]?.place = .own(nil)
            discs[drive] = nil
        }
        if elk_machine_tape(core) == nil {
            insertedTape?.place = .own(nil)
            insertedTape = nil
        }
    }

    // MARK: Telling the host

    /// Has the core keep what's printed and so on, while someone wants it.
    func listen() {
        let wanted = plus1?.onPrinterByte != nil || firstBytePrinter?.onPrinterByte != nil || onCassetteMotor != nil
        if wanted != listening {
            listening = wanted
            elk_machine_set_listening(core, wanted)
        }
    }
    private var listening = false

    /// Tells the host what's happened while the machine ran. (The core
    /// doesn't call out while it's running.)
    func tellHost() {
        if listening {
            var events: [(cycle: UInt64, kind: UInt8, value: UInt8)] = []
            withUnsafeMutablePointer(to: &events) { events in
                elk_machine_take_events(core, events) { context, cycle, kind, value in
                    context!.assumingMemoryBound(to: [(cycle: UInt64, kind: UInt8, value: UInt8)].self)
                        .pointee.append((cycle, kind, value))
                }
            }
            for event in events {
                eventCycle = event.cycle
                if event.kind == 0 {
                    // (They're at the same address.)
                    plus1?.onPrinterByte?(event.value)
                    firstBytePrinter?.onPrinterByte?(event.value)
                } else {
                    onCassetteMotor?(event.value != 0)
                }
            }
            eventCycle = nil
        }
        if let onBatteryRAMChange {
            var changes: [(store: Int, contents: [UInt8])] = []
            withUnsafeMutablePointer(to: &changes) { changes in
                elk_machine_take_battery_ram(core, changes) { context, store, bytes, length in
                    context!.assumingMemoryBound(to: [(store: Int, contents: [UInt8])].self)
                        .pointee.append((Int(store), [UInt8](UnsafeBufferPointer(start: bytes, count: length))))
                }
            }
            for change in changes { onBatteryRAMChange(change.store, change.contents) }
        } else {
            elk_machine_take_battery_ram(core, nil, nil)
        }
        for case let disc? in discs { disc.tellWritten() }
    }
}

/// The ULA's state, as it was when it was asked for.
public struct ElectronULA {
    let state: elk_ula

    public enum CommsMode: UInt8, Sendable {
        case cassetteIn, sound, cassetteOut, unused
    }

    public var screenMode: UInt8 { state.screen_mode }
    /// The paged ROM selected.
    public var romPage: UInt8 { state.rom_page }
    public var counter: UInt8 { state.counter }
    public var commsMode: CommsMode { CommsMode(rawValue: state.comms_mode) ?? .unused }
    public var motorOn: Bool { state.motor_on }
    public var capsLockLight: Bool { state.caps_lock_light }
}
