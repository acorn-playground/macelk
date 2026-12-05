import ElkCapture
import ElkCore
import ElkHost
import ElkLibrary
import ElkROMs
import CoreGraphics
import Foundation
import Observation

/// One Electron and its window's state: the host that runs it, its media,
/// and what the menus and toolbar do to it. (After MacBeeb's.)
@MainActor
@Observable
final class MachineController {
    let host: EmulatorHost
    @ObservationIgnored private let audio: AudioOutput
    let id = UUID()

    /// Every machine, by id (for windows opened for one).
    static var all: [UUID: MachineController] = [:]
    /// What the next Electron window should do once it's open (the welcome
    /// screen's buttons).
    static var pendingLaunch: ((MachineController) -> Void)?
    /// The machine whose window was in front last.
    static weak var frontmost: MachineController?

    private(set) var setup: MachineSetup
    private(set) var paused = false
    private(set) var speedLimited = true
    /// The Plus 3's drives' noises; remembered for new windows.
    var discDriveSounds = UserDefaults.standard.object(forKey: "MacElkDiscDriveSounds") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(discDriveSounds, forKey: "MacElkDiscDriveSounds")
            host.send(.setDiscDriveSounds(discDriveSounds))
        }
    }
    /// Full speed while the cassette motor runs; remembered.
    var fastTape = UserDefaults.standard.object(forKey: "MacElkFastTape") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(fastTape, forKey: "MacElkFastTape")
            host.send(.setFastTape(fastTape))
        }
    }
    /// Loaded once, for every window.
    nonisolated static let driveSounds = ElkROMs.discDriveSounds()
    private(set) var lights = Electron.Lights()
    @ObservationIgnored private var lightsTimer: MainTimer?

    var displayStyle = DisplayStyle.saved {
        didSet { UserDefaults.standard.set(displayStyle.rawValue, forKey: DisplayStyle.defaultsKey) }
    }
    var monitor = Monitor.saved {
        didSet { UserDefaults.standard.set(monitor.rawValue, forKey: Monitor.defaultsKey) }
    }

    /// Opens the hardware window (the window's view watches it).
    var hardwareRequested = false
    /// Opens the debugger window (the window's view watches it).
    var debuggerRequested = false
    /// The debugger has stopped the machine.
    private(set) var debugStopped = false
    /// An agent is holding the machine still between its tool calls.
    private(set) var heldForAgent = false
    /// The host's count of machine replacements, as last seen.
    @ObservationIgnored private var machineCount = 0
    /// The debugger window's model, made when it's first opened.
    @ObservationIgnored private(set) lazy var debugger = DebuggerModel(host: host, machine: self)
    /// Set to open the Settings window (for DocumentationCapture).
    var settingsRequested = false
    /// Set to a window's ID to open it (for DocumentationCapture).
    var windowRequested: String?
    /// Shows the rewind timeline.
    var showingTimeline = false
    /// A brief message over the picture.
    private(set) var toast: String?
    @ObservationIgnored private var toastTask: Task<Void, Never>?

    init() {
        let setup = MachineSetup.saved
        let (configuration, missing) = setup.configuration()
        self.setup = setup
        host = EmulatorHost(configuration: configuration, onBatteryRAMChange: { slot, contents in
            try? Data(contents).write(to: MachineSetup.batteryRAMURL(slot: slot), options: .atomic)
        }, printJobs: PrintCentre.receiver(), discDriveSounds: Self.driveSounds,
           discDriveSoundsOn: UserDefaults.standard.object(forKey: "MacElkDiscDriveSounds") as? Bool ?? true,
           fastTape: UserDefaults.standard.object(forKey: "MacElkFastTape") as? Bool ?? true)
        audio = AudioOutput(host: host)
        sendSDCard(setup)
        host.start()
        audio.start()
        if Joysticks.shared.machine == nil {
            Joysticks.shared.machine = self
        }
        lightsTimer = MainTimer.repeating(every: 1.0 / 15) { [weak self] in
            guard let self else { return }
            let stopped = self.host.debugStop != nil
            if stopped != self.debugStopped {
                self.debugStopped = stopped
            }
            let held = self.host.isHeldForAgent
            if held != self.heldForAgent {
                self.heldForAgent = held
            }
            let (configuration, count) = self.host.currentConfiguration
            if count != self.machineCount {
                self.machineCount = count
                self.machineReplaced(configuration)
            }
            guard let lights = self.host.lights, lights != self.lights else { return }
            self.lights = lights
        }
        Self.all[id] = self
        if Self.frontmost == nil {
            Self.frontmost = self
        }
        if !missing.isEmpty {
            showToast("Can't find \(missing.joined(separator: ", ")): left out")
        }
        DocumentationCapture.start(for: self)
        AgentServer.update()
    }

    func shutDown() {
        audio.stop()
        host.stop()
        lightsTimer?.invalidate()
        Self.all[id] = nil
    }

    /// What's in the machine, for window titles: the disc in drive 0, the
    /// tape, or just the machine.
    var title: String {
        discNames[0] ?? tapeName ?? "Acorn Electron"
    }

    // MARK: Hardware

    /// Changes the hardware, which power cycles. Discs and tape stay in.
    func use(_ new: MachineSetup) {
        guard new != setup else { return }
        setup = new
        new.save()
        let (configuration, missing) = new.configuration()
        sendSDCard(new)
        host.send(.changeMachine(configuration))
        // Drives the new machine hasn't are empty.
        if new.plus3 == nil && !MachineSetup.Cartridge.hasDiscInterface(new) {
            discNames = [:]
            bootDiscPath = nil
        }
        if !missing.isEmpty {
            showToast("Can't find \(missing.joined(separator: ", ")): left out")
        }
    }

    func powerCycle() {
        host.send(.powerCycle)
    }

    /// The machine has been replaced (perhaps by an agent, with different
    /// hardware): the setup follows what's fitted, as after loading a
    /// state. (Cartridges and ROMBox images are files the setup names, so
    /// they're left as they were.)
    private func machineReplaced(_ configuration: Electron.Configuration) {
        var new = setup
        new.memory = configuration.memory
        new.plus1 = configuration.plus1
        new.plus3 = configuration.plus3
        new.joystickInterface = configuration.joystickInterface
        new.printerInterface = configuration.printerInterface
        if new != setup {
            setup = new
        }
    }

    func pressBreak() {
        host.send(.pressBreak)
    }

    /// SHIFT-BREAK: boots the disc (or a cartridge that boots).
    func shiftBreak() {
        host.send(.breakHolding(.shift))
    }

    /// CTRL-BREAK: a hard reset, as at power on, keeping the memory.
    func ctrlBreak() {
        host.send(.breakHolding(.ctrl))
    }

    // MARK: Running

    func togglePause() {
        setPaused(!paused)
    }

    func setPaused(_ value: Bool) {
        paused = value
        host.send(.setPaused(value))
    }

    func toggleSpeedLimit() {
        speedLimited.toggle()
        host.send(.setSpeedLimited(speedLimited))
    }

    /// Pastes the clipboard's text into the Electron as if typed (fast).
    func pasteText() {
        let host = host
        Platform.readClipboardText { text in
            host.send(.paste(text.replacingOccurrences(of: "\r\n", with: "\n")))
        }
    }

    // MARK: Zoom

    static let zoomLevels: [Double] = [0.5, 0.75, 1, 1.25, 1.5, 2]
    @ObservationIgnored private var currentZoom = 1.0
    /// The zoom level the window's at, if it's at one (to within 1%).
    private(set) var zoom: Double? = 1

    func pictureZoomed(_ zoom: Double) {
        currentZoom = zoom
        let level = Self.zoomLevels.first { abs($0 - zoom) < 0.01 * $0 }
        if level != self.zoom {
            self.zoom = level
        }
    }

    func setZoom(_ zoom: Double) {
        NotificationCenter.default.post(name: EmulatorNSView.setZoom, object: host, userInfo: ["zoom": zoom])
    }

    func zoom(in zoomIn: Bool) {
        let next = zoomIn ? Self.zoomLevels.first { $0 > currentZoom * 1.01 } : Self.zoomLevels.last { $0 < currentZoom * 0.99 }
        if let next { setZoom(next) }
    }

    // MARK: Screenshots and recording

    func screenshotPNG() -> Data? {
        guard let frame = host.frame else { return nil }
        return Screenshot.png(pixels: frame.pixels, width: EmulatorHost.Frame.width, height: EmulatorHost.Frame.height)
    }

    func copyScreenshot() {
        guard let png = screenshotPNG() else { return }
        Platform.copyToClipboard(png: png)
        showToast("Screenshot copied")
    }

    func saveScreenshot() {
        guard let png = screenshotPNG() else { return }
        Platform.chooseSaveLocation(.png, suggestedName: "Electron \(Platform.timestamp).png") { url in
            guard let url else { return }
            do {
                try png.write(to: url)
            } catch {
                Platform.showError(error)
            }
        }
    }

    private(set) var recordingURL: URL?

    func toggleRecording() {
        if recordingURL != nil {
            host.send(.stopRecording { error in
                guard let error else { return }
                Task { @MainActor in Platform.showError(error) }
            })
            recordingURL = nil
            return
        }
        Platform.chooseSaveLocation(.movie, suggestedName: "Electron \(Platform.timestamp).mp4") { url in
            guard let url else { return }
            let codec: VideoRecorder.Codec = url.pathExtension.lowercased() == "mov" ? .proRes : .h264
            self.host.send(.startRecording(url, codec))
            self.recordingURL = url
        }
    }

    // MARK: Save states

    func saveState() {
        Platform.chooseSaveLocation(.saveState, suggestedName: "Electron \(Platform.timestamp).\(SaveStateFile.fileExtension)") { url in
            guard let url else { return }
            self.host.send(.saveState(url) { error in
                Task { @MainActor in
                    if let error {
                        Platform.showError(error)
                    } else {
                        self.showToast("State saved")
                    }
                }
            })
        }
    }

    func loadState() {
        Platform.chooseFiles(.saveState) { urls in
            guard let url = urls.first else { return }
            self.loadState(url)
        }
    }

    func loadState(_ url: URL) {
        do {
            let file = try SaveStateFile(data: Data(contentsOf: url))
            host.send(.loadState(file) { error in
                guard let error else { return }
                Task { @MainActor in Platform.showError(error) }
            })
            NotificationCenter.default.post(name: EmulatorNSView.resetKeys, object: host)
            let configuration = file.configuration
            var new = setup
            new.memory = configuration.memory
            new.plus1 = configuration.plus1
            new.plus3 = configuration.plus3
            // (The state's cartridges are its own: kept as they were.)
            setup = new
            discNames = [:]
            bootDiscPath = nil
            tapeName = file.snapshot.hasTape ? "Tape" : nil
            tapePath = nil
            setOwner(nil)
            Platform.noteRecentDocument(url)
            showToast("Loaded \(url.deletingPathExtension().lastPathComponent)")
        } catch {
            Platform.showError(error)
        }
    }

    // MARK: Rewind

    /// Goes back `seconds` of emulated time (as far as the history goes).
    func rewind(seconds: Double) {
        host.send(.perform { m in
            guard let rewinder = m.rewinder, let earliest = rewinder.earliestCycle else { return }
            let back = UInt64(seconds * 2_000_000)
            Self.seek(m, to: m.cycles > earliest + back ? m.cycles - back : earliest)
        })
        showToast("Rewound \(Int(seconds)) second\(seconds == 1 ? "" : "s")")
    }

    /// Seeks to just before `cycle` and runs up to it, so the TV has drawn
    /// the picture (even when paused).
    nonisolated static func seek(_ m: Electron, to cycle: UInt64) {
        guard let rewinder = m.rewinder, let earliest = rewinder.earliestCycle else { return }
        let start = max(earliest, cycle > 80_000 ? cycle - 80_000 : 0)
        try? rewinder.seek(to: start)
        if cycle > m.cycles {
            m.run(cycles: Int(cycle - m.cycles))
        }
    }

    func seek(to cycle: UInt64) {
        host.send(.perform { Self.seek($0, to: cycle) })
    }

    /// The rewind history's points: their cycles, and the current cycle.
    func rewindPoints() async -> (points: [UInt64], now: UInt64) {
        (try? await host.perform { m in (m.rewinder?.points.map(\.cycle) ?? [], m.cycles) }) ?? ([], 0)
    }

    /// A rewind point's thumbnail.
    func rewindThumbnail(_ index: Int) async -> CGImage? {
        let pixels = try? await host.perform { m -> [UInt32] in
            let points = m.rewinder?.points ?? []
            return points.indices.contains(index) ? points[index].thumbnail : []
        }
        guard let pixels, pixels.count == Rewinder.thumbnailWidth * Rewinder.thumbnailHeight else { return nil }
        return Screenshot.image(pixels: pixels, width: Rewinder.thumbnailWidth, height: Rewinder.thumbnailHeight)
    }

    // MARK: Tape

    private(set) var tapeName: String?
    /// The tape file in the recorder (nil for one restored from a state).
    private(set) var tapePath: String?

    func openTape() {
        Platform.chooseFiles(.tapes) { urls in
            guard let url = urls.first else { return }
            self.insertTape(url)
        }
    }

    /// Puts a tape in the recorder and, with `load`, types CHAIN "" to load
    /// its first program (*TAPE first, if a Plus 3 is the filing system).
    ///
    /// `owner`: the Game Library game it is, which owns quick saves (and
    /// names it); otherwise it's the user's file, noted as recent.
    func insertTape(_ url: URL, load: Bool = true, owner: GameOwner? = nil) {
        let tape: Tape
        do {
            let data = [UInt8](try Data(contentsOf: url))
            tape = url.pathExtension.lowercased() == "csw" ? try CSW.tape(data) : try UEF.tape(data)
        } catch {
            Platform.showError(error)
            return
        }
        host.send(.insertTape(tape.state))
        if load {
            typeAtTape("CHAIN \"\"")
        }
        tapeName = owner?.title ?? url.lastPathComponent
        tapePath = url.standardizedFileURL.path
        setOwner(owner)
        if owner == nil {
            Platform.noteRecentDocument(url)
        }
    }

    /// Types a command for the tape filing system (*TAPE first, if a Plus 3
    /// or a disc interface is the filing system).
    private func typeAtTape(_ command: String) {
        let hasDiscs = setup.plus3 != nil || MachineSetup.Cartridge.hasDiscInterface(setup)
        host.send(.paste((hasDiscs ? "*TAPE\n" : "") + command + "\n"))
    }

    /// The SD card image file `setup` has, opened, for the machine; a
    /// card already open stays as it is.
    private var sdCardPath: String?

    private func sendSDCard(_ setup: MachineSetup) {
        guard setup.sdCardPath != sdCardPath else { return }
        sdCardPath = setup.sdCardPath
        let storage = sdCardPath.flatMap { FileSDCardStorage(url: URL(fileURLWithPath: $0)) }
        if sdCardPath != nil && storage == nil {
            showToast("Can't open the SD card image")
        }
        host.send(.setSDCard(storage.map { SendableSDCardStorage($0) }))
    }

    /// A Click cartridge is fitted.
    var hasClick: Bool {
        setup.plus1 && setup.cartridges.contains { if case .click = $0 { true } else { false } }
    }

    /// Presses the Click's button for a moment.
    func pressClickButton() {
        host.send(.perform { $0.setClickButton(true) })
        Task {
            try? await Task.sleep(for: .milliseconds(100))
            host.send(.perform { $0.setClickButton(false) })
        }
    }

    func rewindTape() {
        host.send(.rewindTape)
    }

    /// Recording what the Electron SAVEs to tape (a blank tape in the
    /// recorder, RECORD pressed).
    private(set) var recordingTape = false

    /// Starts recording; or stops, and offers to save what was recorded as
    /// a UEF file.
    func toggleTapeRecording() {
        if !recordingTape {
            recordingTape = true
            host.send(.perform { $0.tapeRecorder = TapeRecorder() })
            return
        }
        recordingTape = false
        Task {
            let result = try? await host.perform { m -> (count: Int, uef: [UInt8]) in
                defer { m.tapeRecorder = nil }
                return (m.tapeRecorder?.byteCount ?? 0, m.tapeRecorder?.uef() ?? [])
            }
            guard let result, result.count > 0 else {
                Platform.showAlert(title: "Nothing was saved to tape",
                                     message: "While recording, SAVE (or *SAVE) a program to the cassette, then stop recording.")
                return
            }
            Platform.chooseSaveLocation(.tapes, suggestedName: "Recording.uef") { url in
                guard let url else { return }
                do {
                    try Data(result.uef).write(to: url)
                    Platform.noteRecentDocument(url)
                } catch {
                    Platform.showError(error)
                }
            }
        }
    }

    func ejectTape() {
        host.send(.insertTape(nil))
        tapeName = nil
        tapePath = nil
        if snapshotOwner?.kind == .tape {
            setOwner(nil)
        }
    }

    // MARK: Controls

    /// What the keyboard and gamepad settings of its own are kept by (see
    /// `KeyboardSettings`): the Game Library game being played, else the
    /// disc image in drive 0, else the tape file. Nil: nothing in.
    var controlsID: String? {
        if let owner = snapshotOwner {
            return "game:" + owner.id
        }
        if let bootDiscPath {
            return "disc:" + bootDiscPath
        }
        return tapePath.map { "tape:" + $0 }
    }

    /// The name to show for `controlsID`.
    var controlsName: String? {
        snapshotOwner?.title ?? discNames[0] ?? (tapePath == nil ? nil : tapeName)
    }

    // MARK: Discs

    /// Disc images in the drives, by drive.
    private(set) var discNames: [Int: String] = [:]
    /// The path of the disc image in drive 0.
    private(set) var bootDiscPath: String?

    func openDisc(drive: Int = 0, boot: Bool = true) {
        Platform.chooseFiles(.discs) { urls in
            guard let url = urls.first else { return }
            self.insertDisc(url, drive: drive, boot: boot)
        }
    }

    func openRecentDisc(_ url: URL) {
        guard FileManager.default.fileExists(atPath: url.path) else {
            RecentDiscs.shared.remove(url)
            Platform.showAlert(title: "“\(url.lastPathComponent)” can’t be found",
                               message: "It may have been moved, renamed or deleted, so it’s been taken off the list.")
            return
        }
        insertDisc(url)
    }

    /// Puts the disc image at `url` in `drive`; writes go back to the file.
    /// A Plus 3 is fitted if there isn't one (with ACP's DFS for a DFS
    /// disc). With `boot`, drive 0's disc is booted.
    ///
    /// `owner`: the Game Library game it is (in drive 0), which owns quick
    /// saves (and names it); otherwise it's the user's file, noted as
    /// recent.
    func insertDisc(_ url: URL, drive: Int = 0, boot: Bool = true, owner: GameOwner? = nil) {
        guard let data = try? Data(contentsOf: url) else {
            Platform.showError(CocoaError(.fileReadUnknown))
            return
        }
        guard let format = Disc.ImageFormat(path: url.path), format != .img, format != .dos else {
            Platform.showAlert(title: "“\(url.lastPathComponent)” isn’t an Electron disc",
                               message: "The Plus 3 reads ADFS discs (.adf, .adl) and, with ACP’s DFS, DFS discs (.ssd, .dsd).")
            return
        }
        let isDFS = format == .ssd || format == .dsd
        let image = [UInt8](data)
        do {
            _ = try Disc.fromImage(image, format: format)
        } catch {
            Platform.showError(error)
            return
        }
        // The hardware it needs: a disc interface cartridge's drives take
        // the disc as it is; otherwise a Plus 3.
        let discInterface = setup.plus3 == nil && MachineSetup.Cartridge.hasDiscInterface(setup)
        var new = setup
        if !discInterface && (new.plus3 == nil || (isDFS && new.plus3 == .adfs)) {
            new.plus3 = isDFS ? .adfsAndDFS : .adfs
            use(new)
            showToast(isDFS ? "Plus 3 fitted, with ACP’s 1770 DFS" : "Plus 3 fitted")
        }
        let writable = FileManager.default.isWritableFile(atPath: url.path)
        host.send(.insertDisc(image: image, format: format, drive: drive, onWrite: { bytes in
            guard writable else { return }
            DispatchQueue.global(qos: .utility).async {
                try? Data(bytes).write(to: url, options: .atomic)
            }
        }))
        discNames[drive] = owner?.title ?? url.lastPathComponent
        if drive == 0 {
            bootDiscPath = url.standardizedFileURL.path
            setOwner(owner)
        }
        if owner == nil {
            Platform.noteRecentDocument(url)
            RecentDiscs.shared.add(url)
        }
        guard boot && drive == 0 else { return }
        if discInterface {
            // Its DFS is the filing system: SHIFT-BREAK boots.
            host.send(.perform { m in
                if m.cycles <= Self.startingCycles {
                    m.runUntilIdle(maxSeconds: 5)
                }
                m.breakHolding(.shift)
            })
            return
        }
        // BREAK in the middle of the OS's power-on start (as when a Plus 3
        // has just been fitted) leaves it half set up, as on a real
        // Electron: so a machine that's starting is let finish first.
        if isDFS {
            // ADFS has the higher priority, so BREAK, then into the DFS and
            // its boot option (*OPT 4, in the catalogue's sector 1).
            let option = image.count > 0x106 ? Int(image[0x106] >> 4 & 3) : 0
            let command = ["", "*LOAD !BOOT\n", "*RUN !BOOT\n", "*EXEC !BOOT\n"][option]
            host.send(.perform { m in
                if m.cycles > Self.startingCycles {
                    m.pressBreak()
                }
                m.runUntilIdle(maxSeconds: 5)
                m.paste("*DISC\n" + command)
            })
        } else {
            host.send(.perform { m in
                if m.cycles <= Self.startingCycles {
                    m.runUntilIdle(maxSeconds: 5)
                }
                m.breakHolding(.shift)
            })
        }
    }

    /// A machine younger than this (1.5 seconds) may still be starting.
    nonisolated static let startingCycles: UInt64 = 3_000_000

    /// Saves a blank, formatted disc where the user says, and puts it in
    /// drive 0 or 1.
    func newDisc(drive: Int, kind: BlankDisc) {
        Platform.chooseSaveLocation(.discs, suggestedName: "Blank.\(kind.format.rawValue)") { url in
            guard let url else { return }
            do {
                try Data(kind.image(title: url.deletingPathExtension().lastPathComponent)).write(to: url, options: .atomic)
            } catch {
                Platform.showError(error)
                return
            }
            self.insertDisc(url, drive: drive, boot: false)
        }
    }

    func ejectDisc(drive: Int) {
        host.send(.insertDisc(image: nil, format: .adf, drive: drive, onWrite: nil))
        discNames[drive] = nil
        if drive == 0 {
            bootDiscPath = nil
            if snapshotOwner?.kind == .disc {
                setOwner(nil)
            }
        }
    }

    /// Opens a file dropped on the window or opened from the Finder: a
    /// disc (booted), a tape (loaded) or a save state.
    @discardableResult
    func open(_ url: URL) -> Bool {
        switch url.pathExtension.lowercased() {
        case _ where Disc.ImageFormat(path: url.path) != nil:
            insertDisc(url)
        case "uef", "csw":
            insertTape(url)
        case SaveStateFile.fileExtension:
            loadState(url)
        default:
            return false
        }
        return true
    }

    // MARK: Game Library and quick saves

    /// The Game Library game in the machine, whose quick saves these are.
    private(set) var snapshotOwner: GameOwner?
    /// Its quick saves, newest first.
    private(set) var snapshotHistory: [SnapshotManifest] = []
    /// A quick save or load is under way.
    private(set) var snapshotBusy = false

    private func setOwner(_ owner: GameOwner?) {
        guard owner != snapshotOwner else { return }
        snapshotOwner = owner
        refreshSnapshotHistory()
    }

    func refreshSnapshotHistory() {
        guard let owner = snapshotOwner else {
            snapshotHistory = []
            return
        }
        Task {
            let history = await GameLibrary.shared.snapshots.history(owner: owner.id)
            if snapshotOwner?.id == owner.id {
                snapshotHistory = history
            }
        }
    }

    /// Whether there's a tape or disc in the machine that playing something
    /// else would take out.
    var isPlayingSomething: Bool {
        discNames[0] != nil || tapeName != nil
    }

    /// Plays a Game Library game: a fresh machine set up as it needs (not
    /// saved as the setup for new windows), its tape or disc in, and
    /// started as it says.
    func play(_ owner: GameOwner, setup new: MachineSetup, media url: URL, start: StartMethod) {
        setup = new
        let (configuration, missing) = new.configuration()
        sendSDCard(new)
        // Always a fresh machine, even if it's the same hardware.
        host.send(.changeMachine(configuration))
        host.send(.insertTape(nil))
        host.send(.insertDisc(image: nil, format: .adf, drive: 0, onWrite: nil))
        host.send(.insertDisc(image: nil, format: .adf, drive: 1, onWrite: nil))
        discNames = [:]
        bootDiscPath = nil
        tapeName = nil
        tapePath = nil
        if !missing.isEmpty {
            showToast("Can't find \(missing.joined(separator: ", ")): left out")
        }
        switch owner.kind {
        case .tape:
            insertTape(url, load: start == .load, owner: owner)
            if case .type(let command) = start {
                let command = command.trimmingCharacters(in: .whitespacesAndNewlines)
                if !command.isEmpty { typeAtTape(command) }
            }
        case .disc:
            insertDisc(url, drive: 0, boot: start == .load, owner: owner)
            if case .type(let command) = start {
                let command = command.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !command.isEmpty else { break }
                // A DFS disc's commands go to the DFS (ADFS is the Plus 3's
                // first choice).
                let format = Disc.ImageFormat(path: url.path)
                let prefix = (format == .ssd || format == .dsd) && new.plus3 != nil ? "*DISC\n" : ""
                host.send(.perform { m in
                    m.runUntilIdle(maxSeconds: 5)
                    m.paste(prefix + command + "\n")
                })
            }
        }
        NotificationCenter.default.post(name: EmulatorNSView.bringToFront, object: host)
    }

    /// Takes a snapshot of the machine, tape, discs and all, for the game
    /// in it.
    func quickSave() {
        guard let owner = snapshotOwner else {
            showToast("Play a game from the Game Library to quick save")
            return
        }
        guard !snapshotBusy else { return }
        snapshotBusy = true
        let manifest = SnapshotManifest(owner: owner.id, gameID: owner.gameID, title: owner.title, mediaKind: owner.kind)
        Task {
            defer { snapshotBusy = false }
            do {
                // One consistent capture, between slices on the emulation
                // thread; everything else happens off it.
                let state = try await host.perform { SaveStateFile($0) }
                let frame = host.frame?.pixels
                let thumbnail = await Task.detached {
                    frame.flatMap { Screenshot.png(pixels: $0, width: EmulatorHost.Frame.width, height: EmulatorHost.Frame.height) }
                }.value
                let library = GameLibrary.shared
                let history = try await library.snapshots.save(state, thumbnailPNG: thumbnail, manifest: manifest)
                if snapshotOwner?.id == owner.id {
                    snapshotHistory = history
                }
                library.noteSnapshotsChanged()
                showToast("Snapshot saved · \(history.count) of \(library.snapshots.limit)")
            } catch {
                showToast("Couldn't save a snapshot")
                Platform.showError(error)
            }
        }
    }

    /// Restores a snapshot (the newest of the game's, by default). It's
    /// checked before the running machine is touched. A disc comes back as
    /// it was saved, in memory: what the game writes to it after that
    /// isn't written back to the file.
    func quickLoad(_ chosen: SnapshotManifest? = nil) {
        guard let manifest = chosen ?? snapshotHistory.first else {
            showToast("No snapshots yet")
            return
        }
        guard !snapshotBusy else { return }
        snapshotBusy = true
        let library = GameLibrary.shared
        Task {
            defer { snapshotBusy = false }
            do {
                let file = try await library.snapshots.load(manifest)
                let error: Error? = await withCheckedContinuation { continuation in
                    host.send(.loadState(file) { continuation.resume(returning: $0) })
                }
                if let error { throw error }
                NotificationCenter.default.post(name: EmulatorNSView.resetKeys, object: host)
                let configuration = file.configuration
                var new = setup
                new.memory = configuration.memory
                new.plus1 = configuration.plus1
                new.plus3 = configuration.plus3
                setup = new
                let kind = manifest.mediaKind ?? (file.snapshot.hasTape ? .tape : .disc)
                discNames = kind == .disc ? [0: manifest.title] : [:]
                bootDiscPath = nil
                tapeName = file.snapshot.hasTape ? (kind == .tape ? manifest.title : "Tape") : nil
                snapshotOwner = GameOwner(id: manifest.owner, gameID: manifest.gameID, title: manifest.title, kind: kind)
                snapshotHistory = await library.snapshots.history(owner: manifest.owner)
                showToast("Snapshot restored")
            } catch {
                Platform.showError(error)
            }
        }
    }

    // MARK: Toast

    func showToast(_ message: String) {
        toast = message
        toastTask?.cancel()
        toastTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.5))
            guard !Task.isCancelled else { return }
            self?.toast = nil
        }
    }
}
