// The Acorn Electron: a 6502, the ULA, 32K of RAM, the OS and BASIC ROMs,
// and whatever is plugged into the expansion port.
//
// The machine runs in 2MHz cycles. The CPU's clock is the ULA's to give:
//
// - ROM (the OS, BASIC, paged ROMs) runs at 2MHz.
// - RAM, the keyboard (paged ROM pages 8 and 9) and I/O (&FC00-&FEFF) run
//   at 1MHz: the ULA stretches the cycle to the next 1MHz boundary, so an
//   access takes 2 or 3 cycles depending on when it starts.
// - In the 80 column modes (0-3) a RAM access waits while the ULA is
//   fetching pixels (the first 80 cycles of each line with pixels): up to
//   40us.
//
// That's ElectronULA.vhd's clock enable logic, and the stretching is done
// as MacBeeb does the BBC Micro's 1MHz bus: the CPU's tick puts the address
// out, and the access happens on the cycle the clock comes back.

public final class Electron {
    // MARK: Configuration

    /// The ROM images the machine and its expansions use.
    public struct ROMSet: Sendable, Equatable, Codable {
        public var os: [UInt8]
        public var basic: [UInt8]
        public var plus1: [UInt8]?
        public var adfs: [UInt8]?
        public var dfs: [UInt8]?
        public var mrbOS: [UInt8]?
        public var soundExpansion: [UInt8]?
        /// The 6502 Second Processor's Tube OS (Tube 1.10).
        public var tubeClient: [UInt8]?

        public init(os: [UInt8], basic: [UInt8], plus1: [UInt8]? = nil, adfs: [UInt8]? = nil, dfs: [UInt8]? = nil,
                    mrbOS: [UInt8]? = nil, soundExpansion: [UInt8]? = nil, tubeClient: [UInt8]? = nil) {
            self.tubeClient = tubeClient
            self.os = os
            self.basic = basic
            self.plus1 = plus1
            self.adfs = adfs
            self.dfs = dfs
            self.mrbOS = mrbOS
            self.soundExpansion = soundExpansion
        }
    }

    /// Faster RAM fitted inside the case.
    public enum MemoryUpgrade: String, Sendable, Codable, CaseIterable {
        case none
        /// A Slogger or Elektuur Turbo board: the bottom 8K (the OS's
        /// workspace, the stack, page zero) in fast RAM of its own.
        case turbo
        /// Slogger's Master RAM Board in Turbo mode: the bottom 12K fast.
        case masterRAMBoardTurbo
        /// The Master RAM Board in 64K (shadow) mode: everything but the
        /// screen in 32K of its own, so BASIC has 28K in every mode. Its
        /// OS 3.00 replaces OS 1.00.
        case masterRAMBoardShadow

        public var usesMasterRAMBoard: Bool { self == .masterRAMBoardTurbo || self == .masterRAMBoardShadow }
    }

    /// What's in a cartridge slot.
    public enum CartridgeKind: Sendable, Equatable, Codable {
        /// A ROM cartridge: one image (8K, 16K or 32K), or the two halves.
        case rom(name: String, lower: [UInt8]?, upper: [UInt8]?)
        /// Complex Software Systems' Sound Expansion.
        case soundExpansion
        /// ACP's Advanced Battery-backed RAM (32K), with what it held.
        case batteryBackedRAM(contents: [UInt8]?)
        /// ACP's Advanced Quarter Meg RAM (256K).
        case quarterMegRAM
        /// Acorn's Tube interface with a 6502 Second Processor, and the
        /// Electron Tube host ROM (elk-tube-1.21.rom) if there is one.
        case tube(hostROM: [UInt8]?)
        /// A disc interface cartridge, with its DFS ROM (8K, 16K or 32K).
        case disc(DiscCartridge.Model, rom: [UInt8])
        /// The Mega Games Cartridge, with its flash image (up to 4MB).
        case megaGames(image: [UInt8])
        /// Slogger's Stop Press 64, with its ROMs.
        case stopPress64(rom: [UInt8])
        /// Slogger's Click, with its ROM and what its RAM held.
        case click(rom: [UInt8], ram: [UInt8]?)
        /// RAMTOP Retro's ElkSD-Plus 1, with its MMFS ROM (the card is
        /// `sdCardStorage`).
        case elkSD(rom: [UInt8])

        public var name: String {
            switch self {
            case .rom(let name, _, _): name
            case .soundExpansion: "Sound Expansion"
            case .batteryBackedRAM: "Advanced Battery-backed RAM"
            case .quarterMegRAM: "Advanced Quarter Meg RAM"
            case .tube: "Tube Interface"
            case .disc(let model, _): model.displayName
            case .megaGames: "Mega Games Cartridge"
            case .stopPress64: "Stop Press 64"
            case .click: "Click"
            case .elkSD: "ElkSD-Plus 1"
            }
        }
    }

    /// A joystick interface on the expansion port (other than the Plus 1's
    /// analogue port).
    public enum JoystickInterface: String, Sendable, Codable, CaseIterable {
        /// First Byte's: one digital joystick at &FCC0.
        case firstByte
    }

    /// A printer interface on the expansion port (other than the Plus 1's).
    public enum PrinterInterface: String, Sendable, Codable, CaseIterable {
        /// First Byte's: a Centronics port at &FC71.
        case firstByte
    }

    /// The disc filing systems a Plus 3 has.
    public enum DiscFilingSystem: String, Sendable, Codable, CaseIterable {
        /// Acorn's ADFS 1.00, as the Plus 3 came.
        case adfs
        /// ADFS, with ACP's 1770 DFS 2.20 too (in page 3) for DFS discs.
        case adfsAndDFS
    }

    public struct Configuration: Sendable, Equatable, Codable {
        public var memory: MemoryUpgrade = .none
        public var plus1 = false
        /// The Plus 1's slots: front (SK1), then rear (SK2).
        public var cartridges: [CartridgeKind?] = [nil, nil]
        /// A Plus 3, with these filing systems; nil if none.
        public var plus3: DiscFilingSystem?
        /// A digital joystick interface; nil if none.
        public var joystickInterface: JoystickInterface?
        /// A printer interface; nil if none.
        public var printerInterface: PrinterInterface?
        /// Sideways ROM and RAM sockets (a ROMBox); none if empty.
        public var romBox: [ROMBox.Socket] = []
        public var roms: ROMSet

        public init(roms: ROMSet, memory: MemoryUpgrade = .none, plus1: Bool = false,
                    cartridges: [CartridgeKind?] = [nil, nil], plus3: DiscFilingSystem? = nil,
                    joystickInterface: JoystickInterface? = nil, romBox: [ROMBox.Socket] = []) {
            self.roms = roms
            self.memory = memory
            self.plus1 = plus1
            self.cartridges = cartridges
            self.plus3 = plus3
            self.joystickInterface = joystickInterface
            self.romBox = romBox
        }
    }

    public let configuration: Configuration

    // MARK: Hardware

    public enum IRQDevice {
        public static let ula: UInt8 = 1 << 0
        public static let expansion: UInt8 = 1 << 1
    }

    public enum NMIDevice {
        public static let expansion: UInt8 = 1 << 0
    }

    public let cpu = M6502(variant: .nmos)
    public var ula = ElectronULA()

    /// The 32K the ULA shows the screen from.
    let ram: UnsafeMutablePointer<UInt8>
    /// The Turbo board's or the Master RAM Board's own RAM (32K).
    let fastRAM: UnsafeMutablePointer<UInt8>
    let os: UnsafeMutablePointer<UInt8>
    let basic: UnsafeMutablePointer<UInt8>

    /// The bottom of RAM that's fast (0 if none), and whether the Master
    /// RAM Board shadows the rest.
    let fastBelow: UInt16
    let shadowing: Bool
    /// The Master RAM Board is switched in (&FC7F bit 7 clear).
    var mrbMapped = true
    /// The last opcode came from the OS's VDU drivers (&C000-&DFFF), which
    /// the Master RAM Board lets at the screen.
    var inVDUDrivers = false

    public private(set) var expansions: [Expansion] = []
    public let plus1: Plus1?
    public let plus3: Plus3?
    public let firstByteJoystick: FirstByteJoystick?
    public let firstBytePrinter: FirstBytePrinter?
    public let romBox: ROMBox?

    /// Called (on the emulation thread) with a battery-backed store's number
    /// and its contents when they've changed, so they can be kept: the
    /// Plus 1 slot's number for ACP's Advanced Battery-backed RAM, 2 more
    /// for a Click.
    public var onBatteryRAMChange: ((Int, [UInt8]) -> Void)? {
        didSet {
            guard let plus1 else { return }
            for slot in 0..<2 {
                guard let cartridge = plus1.slots[slot] as? BatteryBackedCartridge else { continue }
                let handler = onBatteryRAMChange
                let store = cartridge is ClickCartridge ? slot + 2 : slot
                cartridge.onChange = handler.map { handler in { handler(store, $0) } }
            }
        }
    }

    /// The card in an SD cartridge.
    public var sdCardStorage: SDCardStorage? {
        didSet {
            for case let cartridge as ElkSDCartridge in plus1?.slots ?? [] {
                cartridge.card.storage = sdCardStorage
            }
        }
    }

    /// Holds a Click cartridge's button down, or lets it go.
    public func setClickButton(_ down: Bool) {
        for case let click as ClickCartridge in plus1?.slots ?? [] {
            click.buttonDown = down
        }
    }

    /// The disc drives, if there's a Plus 3.
    public var drives: [DiscDrive] { diskController?.drives ?? [] }
    /// The disc controller: the Plus 3's, or a disc cartridge's (the first,
    /// if there are two).
    public private(set) var diskController: WD1770?

    // MARK: Time

    /// 2MHz cycles since power on.
    public internal(set) var cycles: UInt64 = 0
    /// The CPU's clock is stopped, waiting for a 1MHz access.
    var stalled = false
    var stallForRAM = false

    // MARK: Video and sound

    public var tv: TVOutput?
    var unit = VideoUnit()

    var mixer: SoundMixer?
    /// The disc drives' noises (nil: silent), mixed in while audio is
    /// attached. Not saved: they don't change what the machine does.
    public var discDriveSounds: DiscDriveSounds? {
        didSet {
            discNoises = [DiscDriveNoise(), DiscDriveNoise()]
            discNoiseStep = (discDriveSounds?.rate ?? 0) / Double(SoundMixer.chipRate)
        }
    }
    var discNoises = [DiscDriveNoise(), DiscDriveNoise()]
    var discNoiseStep = 0.0
    /// MAME's recordings are quiet: this puts a step's click about level
    /// with the Electron's own beep.
    static let discNoiseGain: Float = 2
    var sampleRing: SampleRing?
    /// When set, every sample is written here too (for recording).
    public var recordingAudio: SampleRing?

    // MARK: Input

    /// Keys down, per column (bits 0-3).
    var keyColumns = InlineArray<14, UInt8>(repeating: 0)
    var keyEvents: [KeyEvent] = []
    var breakHeld = false

    // MARK: Cassette

    public internal(set) var tape: Tape?
    /// Called when the cassette motor switches on or off.
    public var onCassetteMotor: ((Bool) -> Void)?
    var lastMotor = false
    /// Records what's saved to tape, while set.
    public var tapeRecorder: TapeRecorder? {
        didSet {
            ula.recordsTransmitted = tapeRecorder != nil
            tapeRecorder?.motor(ula.motorOn, at: cycles)
        }
    }

    /// Rewind history, if it's being kept (see `enableRewind`).
    public internal(set) var rewinder: Rewinder?

    // MARK: Hooks

    var stopRequested = false
    var opcodeHooks = false
    /// The debugger, if it's been used (see `debugger`).
    public internal(set) var debuggerIfCreated: Debugger?
    /// Set while the debugger wants to see every bus access.
    var debugHooks = false
    var paste: Paste?
    var watchAddress: UInt16?
    public internal(set) var reachedWatchAddress = false
    var watchForIdle = false
    public internal(set) var reachedIdle = false
    var lastActivity: UInt64 = 0
    var pollingSince: UInt64 = 0
    var lastKeyboardPoll: UInt64 = 0
    var screenHash: UInt64 = 0
    var lastScreenHash: UInt64 = 0
    /// The screen before it last changed: the OS flashes the cursor by
    /// writing it into screen memory, so toggling between two pictures
    /// isn't activity.
    var previousScreenHash: UInt64 = 0
    var lastFieldCount = 0
    /// Characters written through WRCHV, when capturing.
    public var capturedOutput: [UInt8] = []
    public var captureOutput = false {
        didSet { updateOpcodeHooks() }
    }

    // MARK: Init

    public init(configuration: Configuration) {
        self.configuration = configuration
        ram = .allocate(capacity: 0x8000)
        ram.initialize(repeating: 0, count: 0x8000)
        fastRAM = .allocate(capacity: 0x8000)
        fastRAM.initialize(repeating: 0, count: 0x8000)

        let roms = configuration.roms
        let osImage = configuration.memory.usesMasterRAMBoard ? (roms.mrbOS ?? roms.os) : roms.os
        os = Self.romPointer(osImage)
        basic = Self.romPointer(roms.basic)

        switch configuration.memory {
        case .none: (fastBelow, shadowing) = (0, false)
        case .turbo: (fastBelow, shadowing) = (0x2000, false)
        case .masterRAMBoardTurbo: (fastBelow, shadowing) = (0x3000, false)
        case .masterRAMBoardShadow: (fastBelow, shadowing) = (0x3000, true)
        }

        if configuration.plus1, let rom = roms.plus1 {
            let plus1 = Plus1(rom: rom)
            for (slot, kind) in configuration.cartridges.enumerated() where slot < 2 {
                plus1.insert(kind.flatMap { Self.makeCartridge($0, roms: roms) }, slot: slot)
            }
            self.plus1 = plus1
            expansions.append(plus1)
        } else {
            plus1 = nil
        }

        if let filingSystem = configuration.plus3 {
            var pagedROMs: [Plus3.PagedROM] = []
            if let adfs = roms.adfs {
                pagedROMs.append(Plus3.PagedROM(page: 4, image: adfs))
            }
            if filingSystem == .adfsAndDFS, let dfs = roms.dfs {
                pagedROMs.append(Plus3.PagedROM(page: 3, image: dfs, writable: true))
            }
            let plus3 = Plus3(roms: pagedROMs)
            self.plus3 = plus3
            expansions.append(plus3)
        } else {
            plus3 = nil
        }

        if configuration.joystickInterface == .firstByte {
            let joystick = FirstByteJoystick()
            firstByteJoystick = joystick
            expansions.append(joystick)
        } else {
            firstByteJoystick = nil
        }

        if configuration.printerInterface == .firstByte {
            let printer = FirstBytePrinter()
            firstBytePrinter = printer
            expansions.append(printer)
        } else {
            firstBytePrinter = nil
        }

        if !configuration.romBox.isEmpty {
            let box = ROMBox(sockets: configuration.romBox)
            romBox = box
            expansions.append(box)
        } else {
            romBox = nil
        }

        diskController = plus3?.fdc
            ?? plus1?.slots.lazy.compactMap { ($0 as? DiscCartridge)?.fdc }.first
        for drive in drives where drive.id < 2 {
            drive.onEvent = { [unowned(unsafe) self, unowned(unsafe) drive] event in
                guard let sounds = self.discDriveSounds else { return }
                self.discNoises[drive.id].event(event, hasDisc: drive.disc != nil, sounds: sounds)
            }
        }

        powerOn()
    }

    deinit {
        ram.deallocate()
        fastRAM.deallocate()
        os.deallocate()
        basic.deallocate()
    }

    static func romPointer(_ image: [UInt8]) -> UnsafeMutablePointer<UInt8> {
        let pointer = UnsafeMutablePointer<UInt8>.allocate(capacity: 0x4000)
        pointer.initialize(repeating: 0xFF, count: 0x4000)
        for (i, byte) in image.prefix(0x4000).enumerated() {
            pointer[i] = byte
        }
        return pointer
    }

    static func makeCartridge(_ kind: CartridgeKind, roms: ROMSet) -> Cartridge? {
        switch kind {
        case .rom(let name, let lower, let upper):
            if let lower, upper == nil {
                return ROMCartridge(name: name, image: lower)
            }
            return ROMCartridge(name: name, lower: lower, upper: upper)
        case .soundExpansion:
            return roms.soundExpansion.map { SoundExpansion(rom: $0) }
        case .batteryBackedRAM(let contents):
            return BatteryBackedRAMCartridge(contents: contents)
        case .quarterMegRAM:
            return QuarterMegRAMCartridge()
        case .tube(let hostROM):
            return roms.tubeClient.map { TubeCartridge(hostROM: hostROM, clientROM: $0) }
        case .disc(let model, let rom):
            return DiscCartridge(model: model, rom: rom)
        case .megaGames(let image):
            return MegaGamesCartridge(image: image)
        case .stopPress64(let rom):
            return StopPress64Cartridge(rom: rom)
        case .click(let rom, let ram):
            return ClickCartridge(rom: rom, ram: ram)
        case .elkSD(let rom):
            return ElkSDCartridge(rom: rom, storage: nil)
        }
    }

    /// Power on: everything reset, RAM cleared.
    public func powerOn() {
        rewinder?.keyframe()
        ram.update(repeating: 0, count: 0x8000)
        fastRAM.update(repeating: 0, count: 0x8000)
        ula.powerOn()
        mrbMapped = true
        inVDUDrivers = false
        stalled = false
        for expansion in expansions {
            expansion.reset(powerOn: true)
        }
        cpu.reset()
    }

    /// BREAK: the CPU and the expansions are reset; the ULA and RAM aren't.
    public func reset() {
        stalled = false
        for expansion in expansions {
            expansion.reset(powerOn: false)
        }
        cpu.reset()
    }

    // MARK: Memory

    /// Where a RAM access goes: the main RAM (which the ULA shows) or the
    /// upgrade's.
    @inline(__always)
    func isFast(_ address: UInt16) -> Bool {
        guard mrbMapped || configuration.memory == .turbo else { return false }
        if address < fastBelow { return true }
        return shadowing && !inVDUDrivers
    }

    /// Reads memory as the CPU would, without side effects (for the
    /// debugger and agents).
    public func peek(_ address: UInt16) -> UInt8 {
        switch address {
        case 0..<0x8000:
            return isFast(address) ? fastRAM[Int(address)] : ram[Int(address)]
        case 0x8000..<0xC000:
            return readPagedROM(address, peek: true) ?? 0xFF
        case 0xFC00..<0xFE00:
            var data: UInt8?
            for expansion in expansions {
                data = Plus1.and(data, expansion.peek(address, page: ula.romPage))
            }
            return data ?? 0xFF
        case 0xFE00..<0xFF00:
            return ula.read(address, peek: true)
        default:
            return os[Int(address & 0x3FFF)]
        }
    }

    /// Writes RAM as the CPU would (anything else is left alone).
    public func poke(_ address: UInt16, _ value: UInt8) {
        guard address < 0x8000 else { return }
        rewinder?.keyframe()
        if isFast(address) {
            fastRAM[Int(address)] = value
        } else {
            ram[Int(address)] = value
        }
    }

    /// The screen memory the ULA reads (main RAM).
    public func peekScreen(_ address: UInt16) -> UInt8 {
        ram[Int(address & 0x7FFF)]
    }

    /// Is the paged ROM selected one of the ULA's own (8-11)?
    @inline(__always)
    var internalPage: Bool { ula.romPage & 0x0C == 0x08 }

    func readPagedROM(_ address: UInt16, peek: Bool) -> UInt8? {
        let page = ula.romPage
        if internalPage {
            if page & 2 != 0 {
                return basic[Int(address & 0x3FFF)]
            }
            return readKeyboard(address)
        }
        var data: UInt8?
        for expansion in expansions {
            data = Plus1.and(data, peek ? expansion.peek(address, page: page) : expansion.read(address, page: page))
        }
        return data
    }

    /// Address lines A0-A13 held low select keyboard columns.
    @inline(__always)
    func readKeyboard(_ address: UInt16) -> UInt8 {
        var data: UInt8 = 0
        var lines = ~address & 0x3FFF
        while lines != 0 {
            let column = lines.trailingZeroBitCount
            data |= keyColumns[column]
            lines &= lines - 1
        }
        return data
    }

    // MARK: Running

    /// Runs up to `count` 2MHz cycles, stopping early (on the exact cycle)
    /// if a watch fires. Returns the cycles run.
    @discardableResult
    public func run(cycles count: Int) -> Int {
        // A debugger stop holds until it's resumed.
        if isStoppedByDebugger {
            return 0
        }
        rewinder?.flushKeyframe()
        stopRequested = false
        var done = 0
        while done < count && !stopRequested {
            // Key events are applied every 0.5ms, on absolute cycle counts,
            // so how the run is divided up doesn't matter (for replay).
            let chunk = min(count - done, 1000 - Int(cycles % 1000))
            if cycles % 1000 == 0 {
                processKeyEvents()
                rewinder?.tick()
            }
            var i = 0
            while i < chunk {
                step()
                i += 1
                if stopRequested { break }
            }
            done += i
        }
        return done
    }

    /// Runs for `seconds` of emulated time.
    public func run(seconds: Double) {
        run(cycles: Int(seconds * 2_000_000))
    }

    /// Runs one 2MHz cycle.
    @inline(__always)
    public func step() {
        let trailingEdge = cycles & 1 != 0

        // CPU.
        if stalled {
            // The clock comes back on a 1MHz boundary, unless the ULA still
            // has the RAM.
            if trailingEdge && !(stallForRAM && ula.contending) {
                stalled = false
            }
        } else if !breakHeld {
            cpu.tick()
            let address = cpu.abus
            if address < 0x8000 {
                if !isFast(address) {
                    stalled = true
                    stallForRAM = true
                }
            } else if address >= 0xFC00 && address < 0xFF00 {
                stalled = true
                stallForRAM = false
            } else if address < 0xC000 && ula.romPage & 0x0E == 0x08 {
                // The keyboard.
                stalled = true
                stallForRAM = false
            }
        }
        if !stalled && !breakHeld {
            access()
        }

        // Video.
        ula.tickVideo(ram: ram, unit: &unit)
        tv?.update(unit)
        if ula.fieldCount != lastFieldCount {
            lastFieldCount = ula.fieldCount
            if watchForIdle { checkWaiting() }
        }

        // Sound, at 250kHz.
        ula.tickSound()
        if cycles & 7 == 0, mixer != nil {
            var level = ula.soundLevel * 0.5
            for expansion in expansions {
                level += expansion.soundLevel()
            }
            if let sounds = discDriveSounds {
                level += (discNoises[0].next(sounds, step: discNoiseStep) + discNoises[1].next(sounds, step: discNoiseStep))
                    * Self.discNoiseGain
            }
            if let sample = mixer!.mix(level: level) {
                sampleRing?.write(sample)
                recordingAudio?.write(sample)
            }
        }

        // 1MHz: the cassette, and the expansions' clocks.
        if trailingEdge {
            if ula.motorOn != lastMotor {
                lastMotor = ula.motorOn
                onCassetteMotor?(lastMotor)
                tapeRecorder?.motor(lastMotor, at: cycles)
            }
            if !ula.transmitted.isEmpty {
                for byte in ula.transmitted {
                    tapeRecorder?.byte(byte, at: cycles)
                }
                ula.transmitted.removeAll()
            }
            if ula.motorOn, let tape, tape.advance() {
                ula.tapeSlot(tape.signal)
            }
            var irq = false, nmi = false
            for expansion in expansions {
                expansion.tick()
                irq = irq || expansion.irq
                nmi = nmi || expansion.nmi
            }
            cpu.setIRQ(IRQDevice.expansion, irq)
            cpu.setNMI(NMIDevice.expansion, nmi)
        }
        cpu.setIRQ(IRQDevice.ula, ula.irq)

        cycles &+= 1
    }

    /// Does the CPU's bus access.
    @inline(__always)
    func access() {
        let address = cpu.abus
        if cpu.access == .write {
            let value = cpu.dbus
            switch address {
            case 0..<0x8000:
                if isFast(address) {
                    fastRAM[Int(address)] = value
                } else {
                    ram[Int(address)] = value
                }
            case 0x8000..<0xC000:
                if !internalPage {
                    let page = ula.romPage
                    for expansion in expansions {
                        expansion.write(address, value, page: page)
                    }
                }
            case 0xFC00..<0xFE00:
                if address == 0xFC7F && configuration.memory.usesMasterRAMBoard {
                    mrbMapped = value & 0x80 == 0
                }
                let page = ula.romPage
                for expansion in expansions {
                    expansion.write(address, value, page: page)
                }
            case 0xFE00..<0xFF00:
                ula.write(address, value)
            default:
                break
            }
            if debugHooks {
                debuggerIfCreated.unsafelyUnwrapped.accessed(address, .write)
            }
            return
        }

        if cpu.access == .opcode {
            inVDUDrivers = address & 0xE000 == 0xC000
        }
        switch address {
        case 0..<0x8000:
            cpu.dbus = isFast(address) ? fastRAM[Int(address)] : ram[Int(address)]
        case 0x8000..<0xC000:
            if let data = readPagedROM(address, peek: false) {
                cpu.dbus = data
            }
        case 0xFC00..<0xFE00:
            var data: UInt8?
            let page = ula.romPage
            for expansion in expansions {
                data = Plus1.and(data, expansion.read(address, page: page))
            }
            // (Nothing answering leaves the bus as it was.)
            if let data { cpu.dbus = data }
        case 0xFE00..<0xFF00:
            cpu.dbus = ula.read(address)
        default:
            cpu.dbus = os[Int(address & 0x3FFF)]
        }
        if debugHooks {
            debuggerIfCreated.unsafelyUnwrapped.accessed(address, cpu.access)
        }
        if opcodeHooks && cpu.access == .opcode {
            opcodeFetched()
        }
    }

    // MARK: Peripherals

    public func insertTape(_ newTape: Tape?) {
        tape = newTape
        rewinder?.keyframe()
    }

    public func rewindTape() {
        tape?.rewind()
        rewinder?.keyframe()
    }

    public func insertDisc(_ disc: Disc?, drive: Int = 0) {
        guard drive < drives.count else { return }
        drives[drive].insert(disc)
        rewinder?.keyframe()
    }

    /// Sets a joystick's position (x and y from -1, left or down, to 1,
    /// right or up) and fire button: the Plus 1's joystick 0 or 1, and a
    /// digital interface's (joystick 0).
    public func setJoystick(_ index: Int, x: Double, y: Double, fire: Bool) {
        rewinder?.record(.joystick(index, x: x, y: y, fire: fire))
        applyJoystick(index, x: x, y: y, fire: fire)
    }

    func applyJoystick(_ index: Int, x: Double, y: Double, fire: Bool) {
        plus1?.setJoystick(index, x: x, y: y, fire: fire)
        if index == 0 {
            firstByteJoystick?.setJoystick(x: x, y: y, fire: fire)
        }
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
        Lights(capsLock: ula.capsLockLight, cassetteMotor: ula.motorOn,
               disc: diskController.map { fdc in (0..<2).contains { fdc.driveLight($0) } } ?? false)
    }

    // MARK: Audio

    public func attachAudio(sampleRate: Int, ring: SampleRing) {
        mixer = SoundMixer(outputRate: sampleRate)
        sampleRing = ring
    }

    public func detachAudio() {
        mixer = nil
        sampleRing = nil
    }
}
