import ElkCapture
import ElkCore
import ElkPrint
import Foundation
import Synchronization

/// Runs an Electron on its own thread. Everything else talks to it through
/// commands (in) and published frames, lights and audio samples (out); the
/// machine itself is only touched on the emulation thread. (After MacBeeb's
/// EmulatorHost.)
public final class EmulatorHost: @unchecked Sendable {
    public enum Command: Sendable {
        case key(ElkKey, down: Bool)
        case paste(String)
        case type(String)
        case releaseAllKeys
        case joystick(Int, x: Double, y: Double, fire: Bool)
        /// Power off and on again. Discs and the tape stay in.
        case powerCycle
        /// Power cycles into a different configuration (expansions,
        /// memory). Discs and the tape stay in.
        case changeMachine(Electron.Configuration)
        /// Puts a disc image in a drive; nil ejects. `onWrite` gets the
        /// updated image whenever the Electron writes to the disc.
        case insertDisc(image: [UInt8]?, format: Disc.ImageFormat, drive: Int, onWrite: (@Sendable ([UInt8]) -> Void)?)
        /// Puts a tape in the recorder (a `Tape`'s state); nil ejects.
        case insertTape(Tape.State?)
        case rewindTape
        case pressBreak
        case breakHolding(ElkKey)
        case setPaused(Bool)
        case setSpeedLimited(Bool)
        /// Turns the disc drives' noises on or off.
        case setDiscDriveSounds(Bool)
        /// Runs at full speed while the cassette motor's on.
        case setFastTape(Bool)
        /// The SD card for an SD cartridge (this machine's and the next's).
        case setSDCard(SendableSDCardStorage?)
        case startRecording(URL, VideoRecorder.Codec)
        case stopRecording(completion: @Sendable (Error?) -> Void)
        /// Saves the machine's state to a file; `completion` gets any error.
        case saveState(URL, completion: @Sendable (Error?) -> Void)
        /// Replaces the machine with one restored from a save state, keys
        /// released. `completion` gets any error (on the emulation thread).
        case loadState(SaveStateFile, completion: @Sendable (Error?) -> Void)
        /// Rewinds to a cycle in the history.
        case seek(UInt64)
        /// Runs a closure on the emulation thread with the machine.
        case perform(@Sendable (Electron) -> Void)
        /// Runs a closure on the emulation thread with the machine's
        /// session (for agents' tools).
        case session(@Sendable (MachineSession) -> Void)
    }

    public struct Frame: Sendable {
        public var pixels: [UInt32]
        public var number: Int
        public static let width = TVOutput.width
        public static let height = TVOutput.height
    }

    public let audioRing: SampleRing
    public let sampleRate: Int

    private let commands = Mutex<[Command]>([])
    private let hasCommands = Atomic<Bool>(false)
    private let latestFrame = Mutex<Frame?>(nil)
    private let latestLights = Mutex<Electron.Lights?>(nil)
    private let latestDebugStop = Mutex<(reason: StopReason?, count: Int)>((nil, 0))
    private let running = Atomic<Bool>(true)
    private let heldForAgent = Atomic<Bool>(false)
    private let latestConfiguration: Mutex<(configuration: Electron.Configuration, count: Int)>
    private let audioActive = Atomic<Bool>(false)
    private let emulatedCycles = Atomic<Int>(0)
    private var thread: Thread?

    fileprivate var configuration: Electron.Configuration

    /// Called (on the emulation thread) with a Plus 1 slot and a
    /// battery-backed RAM cartridge's contents when they change, to keep
    /// them.
    let onBatteryRAMChange: (@Sendable (Int, [UInt8]) -> Void)?
    /// Gets each print job from the Plus 1's printer port as it prints (on
    /// the emulation thread).
    let printJobs: (@Sendable (PrintJob) -> Void)?
    /// The drives' noises, played while `discDriveSoundsOn`.
    let discDriveSounds: DiscDriveSounds?
    private var discDriveSoundsOn: Bool
    private var spooler: PrintSpooler?

    public init(configuration: Electron.Configuration, sampleRate: Int = 48_000,
                onBatteryRAMChange: (@Sendable (Int, [UInt8]) -> Void)? = nil,
                printJobs: (@Sendable (PrintJob) -> Void)? = nil,
                discDriveSounds: DiscDriveSounds? = nil, discDriveSoundsOn: Bool = true,
                fastTape: Bool = false) {
        self.fastTape = fastTape
        self.printJobs = printJobs
        self.discDriveSounds = discDriveSounds
        self.discDriveSoundsOn = discDriveSoundsOn
        self.configuration = configuration
        self.sampleRate = sampleRate
        self.onBatteryRAMChange = onBatteryRAMChange
        latestConfiguration = Mutex((configuration, 0))
        // 0.5s of audio.
        audioRing = SampleRing(capacity: sampleRate / 2)
    }

    deinit {
        stop()
    }

    public func start() {
        guard thread == nil else { return }
        let thread = Thread { [unowned self] in self.threadMain() }
        thread.name = "Electron"
        thread.qualityOfService = .userInteractive
        self.thread = thread
        thread.start()
    }

    public func stop() {
        running.store(false, ordering: .releasing)
    }

    public func send(_ command: Command) {
        commands.withLock { $0.append(command) }
        hasCommands.store(true, ordering: .releasing)
    }

    /// The most recent complete frame.
    public var frame: Frame? {
        latestFrame.withLock { $0 }
    }

    /// The machine's lights, as of the last slice.
    public var lights: Electron.Lights? {
        latestLights.withLock { $0 }
    }

    /// Why the debugger has stopped the machine, if it has. (The machine
    /// doesn't run while it's stopped, as if paused.)
    public var debugStop: StopReason? {
        latestDebugStop.withLock { $0.reason }
    }

    /// The debugger's stop and its count, which changes with every stop
    /// (so two stops for the same reason can be told apart).
    public var debugStopState: (reason: StopReason?, count: Int) {
        latestDebugStop.withLock { $0 }
    }

    /// Call when audio output starts or stops consuming `audioRing`. While
    /// audio is active it paces the emulation.
    public func setAudioActive(_ active: Bool) {
        audioActive.store(active, ordering: .releasing)
    }

    /// Whether an agent is holding the machine still between its tool calls
    /// (it runs only while they do).
    public var isHeldForAgent: Bool { heldForAgent.load(ordering: .acquiring) }

    public func setHeldForAgent(_ held: Bool) {
        heldForAgent.store(held, ordering: .releasing)
    }

    /// The machine's hardware now, and a count that changes whenever the
    /// machine is replaced (a power cycle, a change of hardware, a save
    /// state loaded), whoever did it.
    public var currentConfiguration: (configuration: Electron.Configuration, count: Int) {
        latestConfiguration.withLock { $0 }
    }

    /// Where agents' tools run: on the emulation thread, with the machine's
    /// session. `perform` waits for the result, so don't call it from the
    /// emulation thread.
    public var agentContext: MachineContext { HostContext(host: self) }

    /// Total 2MHz cycles emulated.
    public var cycles: Int {
        emulatedCycles.load(ordering: .relaxed)
    }

    /// Runs `body` on the emulation thread and returns its result, without
    /// blocking the caller.
    public func perform<T: Sendable>(_ body: @escaping @Sendable (Electron) throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            send(.perform { machine in
                continuation.resume(with: Result { try body(machine) })
            })
        }
    }

    // MARK: Emulation thread

    fileprivate var machine: Electron!
    fileprivate var tv = TVOutput()
    fileprivate var recorder: MachineRecorder?
    private var lastPublishedFrame = -1
    /// Counts frames published.
    private var frameNumber = 0
    private var paused = false
    private var speedLimited = true
    private var fastTape: Bool
    private var sdCard: SendableSDCardStorage?
    /// Was running flat out for the tape at the last slice.
    private var hurryingTape = false
    /// Where each drive's disc is written back to, while it's the disc that
    /// was put in with it.
    private var writeBacks: [Int: (disc: Disc, format: Disc.ImageFormat, write: @Sendable ([UInt8]) -> Void)] = [:]

    private func makeMachine(_ configuration: Electron.Configuration) -> Electron {
        Electron(configuration: configuration)
    }

    private func attach() {
        machine.tv = tv
        if machine.rewinder == nil {
            machine.enableRewind()
        }
        machine.attachAudio(sampleRate: sampleRate, ring: audioRing)
        machine.onBatteryRAMChange = onBatteryRAMChange
        machine.sdCardStorage = sdCard?.storage
        machine.discDriveSounds = discDriveSoundsOn ? discDriveSounds : nil
        spooler?.machineStopped()
        spooler = nil
        if let printJobs, machine.plus1 != nil || machine.firstBytePrinter != nil {
            let spooler = PrintSpooler(printer: machine.plus1 != nil ? "Plus 1 Printer" : "First Byte Printer", onJob: printJobs)
            self.spooler = spooler
            let receive: (UInt8) -> Void = { [unowned machine] byte in spooler.receive(byte, at: machine.cycles) }
            machine.plus1?.onPrinterByte = receive
            machine.firstBytePrinter?.onPrinterByte = receive
        }
        lastPublishedFrame = -1
    }

    /// Replaces the machine, moving the media across.
    fileprivate func replace(with newMachine: Electron, keepMedia: Bool) {
        try? recorder?.finish()
        recorder = nil
        let old = machine
        machine = newMachine
        // Breakpoints carry over (not a stop).
        if let debugger = old?.debuggerIfCreated {
            machine.debugger.adopt(debugger)
        }
        configuration = newMachine.configuration
        latestConfiguration.withLock { $0 = (newMachine.configuration, $0.count + 1) }
        tv = TVOutput()
        attach()
        if keepMedia, let old {
            for (index, drive) in old.drives.enumerated() where index < machine.drives.count {
                machine.drives[index].insert(drive.disc)
            }
            machine.insertTape(old.tape)
        } else {
            writeBacks = [:]
        }
    }

    private func insertDisc(image: [UInt8]?, format: Disc.ImageFormat, drive: Int,
                            onWrite: (@Sendable ([UInt8]) -> Void)?) {
        guard let image else {
            machine.insertDisc(nil, drive: drive)
            writeBacks[drive] = nil
            return
        }
        do {
            let disc = try Disc.fromImage(image, format: format)
            if let onWrite {
                disc.onTrackWritten = { [unowned disc] _, _ in
                    if let bytes = try? disc.toImage(format) {
                        onWrite(bytes)
                    }
                }
                writeBacks[drive] = (disc, format, onWrite)
            } else {
                writeBacks[drive] = nil
            }
            machine.insertDisc(disc, drive: drive)
        } catch {
            NSLog("MacElk: bad disc image: \(error)")
        }
    }

    /// Runs the queued commands. Returns whether emulated time jumped or
    /// the machine changed (so wall-clock pacing starts again).
    private func runCommands() -> Bool {
        guard hasCommands.exchange(false, ordering: .acquiringAndReleasing) else { return false }
        var restart = false
        for command in commands.withLock({ list -> [Command] in
            defer { list.removeAll() }
            return list
        }) {
            switch command {
            case .key(let key, let down):
                machine.setKey(key, down: down)
            case .paste(let text):
                machine.paste(text)
            case .type(let text):
                machine.type(text)
            case .releaseAllKeys:
                machine.releaseAllKeys()
            case .joystick(let index, let x, let y, let fire):
                machine.setJoystick(index, x: x, y: y, fire: fire)
            case .powerCycle:
                replace(with: makeMachine(configuration), keepMedia: true)
                restart = true
            case .changeMachine(let newConfiguration):
                replace(with: makeMachine(newConfiguration), keepMedia: true)
                restart = true
            case .insertDisc(let image, let format, let drive, let onWrite):
                insertDisc(image: image, format: format, drive: drive, onWrite: onWrite)
            case .insertTape(let tape):
                machine.insertTape(tape.map(Tape.init(state:)))
            case .rewindTape:
                machine.rewindTape()
            case .pressBreak:
                machine.pressBreak()
            case .breakHolding(let key):
                machine.breakHolding(key)
            case .setPaused(let value):
                paused = value
                restart = true
            case .setSpeedLimited(let value):
                speedLimited = value
                restart = true
            case .setSDCard(let storage):
                sdCard = storage
                machine.sdCardStorage = storage?.storage
            case .setFastTape(let on):
                fastTape = on
                restart = true
            case .setDiscDriveSounds(let on):
                discDriveSoundsOn = on
                machine.discDriveSounds = on ? discDriveSounds : nil
            case .startRecording(let url, let codec):
                do {
                    try recorder?.finish()
                    recorder = try MachineRecorder(machine: machine, tv: tv, url: url, codec: codec, sampleRate: sampleRate)
                } catch {
                    NSLog("MacElk: can't record: \(error)")
                }
            case .stopRecording(let completion):
                do {
                    try recorder?.finish()
                    recorder = nil
                    completion(nil)
                } catch {
                    recorder = nil
                    completion(error)
                }
            case .saveState(let url, let completion):
                do {
                    try SaveStateFile(machine).data().write(to: url, options: .atomic)
                    completion(nil)
                } catch {
                    completion(error)
                }
            case .loadState(let file, let completion):
                do {
                    let restored = try file.makeMachine()
                    restored.releaseAllKeys()
                    replace(with: restored, keepMedia: false)
                    restart = true
                    completion(nil)
                } catch {
                    completion(error)
                }
            case .seek(let cycle):
                do {
                    try machine.rewinder?.seek(to: cycle)
                    // The picture as it was then (the TV saw the replay).
                    publishFrame(force: true)
                } catch {
                    NSLog("MacElk: can't rewind: \(error)")
                }
                restart = true
            case .perform(let body):
                body(machine)
                restart = true
            case .session(let body):
                body(HostSession(host: self))
                publishFrame(force: false)
                restart = true
            }
        }
        return restart
    }

    private var isAudioActive: Bool { audioActive.load(ordering: .acquiring) }

    private func threadMain() {
        machine = makeMachine(configuration)
        attach()
        let clock = ContinuousClock()
        var wallStart = clock.now
        var wallStartCycles = machine.cycles

        // Run in slices of 1ms of emulated time.
        let sliceCycles = 2_000
        // Keep this much audio queued: enough to ride out scheduling hiccups.
        let audioTarget = sampleRate * 40 / 1000

        func resetWallClock() {
            wallStart = clock.now
            wallStartCycles = machine.cycles
        }

        while running.load(ordering: .acquiring) {
            if runCommands() {
                resetWallClock()
                publish()
            }
            // A debugger stop holds the machine as pausing does.
            if paused || machine.isStoppedByDebugger || isHeldForAgent {
                publishDebugStop()
                Thread.sleep(forTimeInterval: 0.005)
                resetWallClock()
                continue
            }

            // Pace: by the audio queue if audio is playing, else by the wall
            // clock. Fast Tape lets the machine go flat out while the
            // cassette motor runs.
            let hurry = fastTape && machine.ula.motorOn
            if hurry != hurryingTape {
                hurryingTape = hurry
                resetWallClock()
            }
            if speedLimited && !hurry {
                if isAudioActive {
                    if audioRing.count >= audioTarget {
                        Thread.sleep(forTimeInterval: 0.001)
                        continue
                    }
                    resetWallClock()
                } else {
                    let elapsed = clock.now - wallStart
                    let elapsedCycles = Int(Double(elapsed.components.seconds) * 2e6
                        + Double(elapsed.components.attoseconds) / 1e18 * 2e6)
                    if Int(machine.cycles - wallStartCycles) >= elapsedCycles {
                        Thread.sleep(forTimeInterval: 0.001)
                        continue
                    }
                }
            }

            machine.run(cycles: sliceCycles)
            if let active = recorder {
                do {
                    try active.capture()
                } catch {
                    NSLog("MacElk: recording failed: \(error)")
                    recorder = nil
                }
            }
            publishFrame(force: false)
            publish()
            spooler?.idle(at: machine.cycles)
        }
        try? recorder?.finish()
        spooler?.machineStopped()
    }

    fileprivate func publishFrame(force: Bool) {
        guard force || tv.frameCount != lastPublishedFrame else { return }
        lastPublishedFrame = tv.frameCount
        frameNumber += force ? 2 : 1
        let frame = Frame(pixels: tv.lastFrame, number: frameNumber)
        latestFrame.withLock { $0 = frame }
    }

    fileprivate func publish() {
        emulatedCycles.store(Int(machine.cycles), ordering: .relaxed)
        let lights = machine.lights
        latestLights.withLock { $0 = lights }
        publishDebugStop()
    }

    private var publishedStopCount = 0
    private var publishedStop: StopReason?

    /// Publishes the debugger's stop, when it changes.
    private func publishDebugStop() {
        guard let debugger = machine.debuggerIfCreated else { return }
        let stop = debugger.stopReason
        let count = debugger.stopCount
        guard stop != publishedStop || count != publishedStopCount else { return }
        publishedStop = stop
        publishedStopCount = count
        latestDebugStop.withLock { $0 = (stop, count) }
    }
}

/// Runs agents' tools on a host's emulation thread.
private struct HostContext: MachineContext {
    let host: EmulatorHost

    func perform<T: Sendable>(_ body: @escaping @Sendable (MachineSession) throws -> T) throws -> T {
        let result = Mutex<Result<T, Error>?>(nil)
        let done = DispatchSemaphore(value: 0)
        host.send(.session { session in
            let value = Result { try body(session) }
            result.withLock { $0 = value }
            done.signal()
        })
        done.wait()
        return try result.withLock { $0! }.get()
    }
}

/// The host's machine as a session, on the emulation thread (only for the
/// length of a command).
private final class HostSession: MachineSession {
    private unowned let host: EmulatorHost

    init(host: EmulatorHost) {
        self.host = host
    }

    var machine: Electron { host.machine }
    var tv: TVOutput { host.tv }

    /// Runs in 1ms slices, so recording, the picture and the cycle count
    /// keep up during long runs.
    func advance(cycles: Int) {
        var remaining = cycles
        while remaining > 0 && !host.machine.isStoppedByDebugger {
            let slice = min(remaining, 2_000)
            host.machine.run(cycles: slice)
            remaining -= slice
            if let active = host.recorder {
                do {
                    try active.capture()
                } catch {
                    NSLog("MacElk: recording failed: \(error)")
                    host.recorder = nil
                }
            }
            host.publishFrame(force: false)
        }
        host.publish()
    }

    func powerCycle(configuration: Electron.Configuration?) {
        host.replace(with: Electron(configuration: configuration ?? host.configuration), keepMedia: true)
    }

    func startRecording(to url: URL, codec: VideoRecorder.Codec) throws {
        try host.recorder?.finish()
        host.recorder = try MachineRecorder(machine: host.machine, tv: host.tv, url: url, codec: codec,
                                            sampleRate: host.sampleRate)
    }

    func stopRecording() throws {
        defer { host.recorder = nil }
        try host.recorder?.finish()
    }

    var isRecording: Bool { host.recorder != nil }

    func replace(with machine: Electron) {
        machine.releaseAllKeys()
        host.replace(with: machine, keepMedia: false)
    }

    var heldBetweenCalls: Bool {
        get { host.isHeldForAgent }
        set { host.setHeldForAgent(newValue) }
    }

    var runsBetweenCalls: Bool { true }
}

/// An SD card's storage, handed to the emulation thread (which alone uses
/// it from then on).
public struct SendableSDCardStorage: @unchecked Sendable {
    public let storage: SDCardStorage

    public init(_ storage: SDCardStorage) {
        self.storage = storage
    }
}
