import AppKit
import ElkCore

/// Pictures of the app's windows, for documentation (and for checking the
/// app looks right). After MacBeeb's.
///
/// Only with the MacElkCaptureDirectory default set (e.g. as a launch
/// argument, `-MacElkCaptureDirectory DIR`). Then other processes can post
/// distributed notifications:
///
/// - `com.accidentalfish.macelk.capture`, object a name: writes
///   NAME-WINDOW.png for each window (main, hardware, settings, …), the
///   emulator's picture drawn in (a cached display leaves Metal out).
/// - `com.accidentalfish.macelk.type`, object text: types it.
/// - `com.accidentalfish.macelk.do`, object an action: `hardware` (opens
///   the hardware window), `debugger` (opens the debugger), `debugpause`
///   (the debugger's Pause or Continue), `debugstep` (Step Into),
///   `debugbreak` (a breakpoint at the PC and a watchpoint),
///   `timeline`, `settings`, `printcentre`, `welcome`, `mcp` (Connect an AI Agent), `mcplog` (MCP Activity), `pause`, `plus1`, `plus3`, `text` (writes the screen's
///   text and the CPU's state to text.txt); for the Game Library,
///   `library` (opens it), `select:ID` (opens it showing a top 20 game's
///   details, or `select:mygames` for My Games), `play:ID` (plays a top 20
///   game in the machine in front), `addgame:PATH` (adds a tape, disc or
///   picture to My Games, opening its details sheet, captured as
///   NAME-sheet.png), `quicksave` and `quickload`.
/// - `com.accidentalfish.macelk.open`, object a path: opens it as if
///   dropped on the window (a disc, tape or save state).
@MainActor
enum DocumentationCapture {
    static let captureNotification = Notification.Name("com.accidentalfish.macelk.capture")
    static let typeNotification = Notification.Name("com.accidentalfish.macelk.type")
    static let doNotification = Notification.Name("com.accidentalfish.macelk.do")
    static let openNotification = Notification.Name("com.accidentalfish.macelk.open")

    static func start(for machine: MachineController) {
        guard let directory = UserDefaults.standard.string(forKey: "MacElkCaptureDirectory") else { return }
        let center = DistributedNotificationCenter.default()
        center.addObserver(forName: captureNotification, object: nil, queue: .main) { notification in
            let name = notification.object as? String ?? "capture"
            Task { @MainActor in
                await captureWindows(to: URL(fileURLWithPath: directory), name: name)
            }
        }
        center.addObserver(forName: typeNotification, object: nil, queue: .main) { notification in
            let text = (notification.object as? String ?? "").replacingOccurrences(of: "\\n", with: "\n")
            MainActor.assumeIsolated {
                machine.host.send(.type(text))
            }
        }
        center.addObserver(forName: openNotification, object: nil, queue: .main) { notification in
            let path = notification.object as? String ?? ""
            MainActor.assumeIsolated {
                _ = machine.open(URL(fileURLWithPath: path))
            }
        }
        center.addObserver(forName: doNotification, object: nil, queue: .main) { notification in
            let action = notification.object as? String ?? ""
            MainActor.assumeIsolated {
                switch action {
                case "hardware": machine.hardwareRequested = true
                case "debugger": machine.debuggerRequested = true
                case "debugpause": machine.debugger.pauseOrContinue()
                case "debugstep": machine.debugger.run(.stepInto)
                case "debugbreak":
                    // A breakpoint at the PC, and a watchpoint on the zero page.
                    machine.host.send(.perform { m in
                        m.debugger.toggleBreakpoint(at: m.instructionAddress)
                        _ = try? m.debugger.add(Breakpoint(kind: .write, start: 0x70, end: 0x8F, condition: "A != 0"))
                    })
                    machine.debugger.refresh()
                case "timeline": machine.showingTimeline = true
                case "settings": machine.settingsRequested = true
                case "printcentre": machine.windowRequested = PrintCentre.windowID
                case "welcome": machine.windowRequested = WelcomeView.windowID
                case "mcp": machine.windowRequested = MCPSetupView.windowID
                case "mcplog": machine.windowRequested = AgentLogView.windowID
                case "library": machine.windowRequested = BookshelfView.windowID
                case "quicksave": machine.quickSave()
                case "quickload": machine.quickLoad()
                case _ where action.hasPrefix("select:"):
                    machine.windowRequested = BookshelfView.windowID
                    GameLibrary.shared.requestedSelection = String(action.dropFirst("select:".count))
                case _ where action.hasPrefix("play:"):
                    // Once, not once per machine.
                    guard machine === (MachineController.frontmost ?? machine),
                          let game = GameLibrary.shared.catalogue.game(id: String(action.dropFirst("play:".count))) else { break }
                    Player.play(game) { machine.windowRequested = MachineWindow.windowID }
                case _ where action.hasPrefix("addgame:"):
                    guard machine === (MachineController.frontmost ?? machine) else { break }
                    machine.windowRequested = BookshelfView.windowID
                    GameLibrary.shared.addFiles([URL(fileURLWithPath: String(action.dropFirst("addgame:".count)))])
                case "pause": machine.togglePause()
                case "text":
                    // The screen's text and the CPU's state, in NAME-text.txt.
                    let url = URL(fileURLWithPath: directory).appendingPathComponent("text.txt")
                    machine.host.send(.perform { m in
                        // Where the CPU's been over 40ms, by page.
                        var pages: [Int: Int] = [:]
                        m.capturedOutput = []
                        m.captureOutput = true
                        defer { m.captureOutput = false }
                        for _ in 0..<400_000 {
                            m.run(cycles: 1)
                            pages[Int(m.cpu.pc >> 8), default: 0] += 1
                        }
                        let trace = pages.sorted { $0.value > $1.value }.prefix(8)
                            .map { "\(String($0.key, radix: 16)):\($0.value)" }.joined(separator: " ")
                        let text = m.screenText().joined(separator: "\n")
                            + "\nPC \(String(m.cpu.pc, radix: 16)) cycles \(m.cycles) mode \(m.ula.screenMode)"
                            + " typing \(m.isTyping) pasting \(m.isPasting)"
                            + " \(m.inputDescription) pages \(trace)"
                            + " output \(m.capturedOutput.prefix(200).map { String($0) }.joined(separator: ","))"
                            + " drives \(m.drives.map { $0.disc != nil }) config \(m.configuration.plus3.map { "\($0)" } ?? "-")\n"
                        try? text.write(to: url, atomically: true, encoding: .utf8)
                    })
                case "plus1":
                    var new = machine.setup
                    new.plus1.toggle()
                    machine.use(new)
                case "plus3":
                    var new = machine.setup
                    new.plus3 = new.plus3 == nil ? .adfs : nil
                    machine.use(new)
                case "controls":
                    // Machine > Controls for This Game.
                    KeyboardSettings.shared.noteName(machine.controlsName, for: machine.controlsID)
                    KeyboardSettings.shared.editingGame = machine.controlsID
                    UserDefaults.standard.set("keyboard", forKey: SettingsView.tabKey)
                    machine.settingsRequested = true
                case "f1":
                    // F1 through the window, as a Mac key press (FUNC and 1).
                    Task { await pressThroughWindow([(0x7A, "")]) }
                case _ where action.hasPrefix("gamekeys:"):
                    Task { await typeThroughWindowWithGameKeys(String(action.dropFirst("gamekeys:".count)), machine) }
                default: break
                }
            }
        }
    }

    /// Presses keys (Mac key codes, and the characters they type) through
    /// the emulator's window, as the keyboard would.
    static func pressThroughWindow(_ keys: [(UInt16, String)]) async {
        guard let window = NSApp.windows.first(where: { $0.firstResponder is EmulatorNSView }),
              let view = window.firstResponder as? EmulatorNSView else { return }
        for (code, characters) in keys {
            for type in [NSEvent.EventType.keyDown, .keyUp] {
                guard let event = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [], timestamp: 0,
                                                   windowNumber: window.windowNumber, context: nil,
                                                   characters: characters, charactersIgnoringModifiers: characters,
                                                   isARepeat: false, keyCode: code) else { continue }
                if type == .keyDown { view.keyDown(with: event) } else { view.keyUp(with: event) }
                try? await Task.sleep(for: .milliseconds(80))
            }
        }
    }

    /// Presses Q with `tape` in the recorder, which has Q mapped to 9 for
    /// it alone, then with it ejected, then Return: "9Q" is typed.
    static func typeThroughWindowWithGameKeys(_ tape: String, _ machine: MachineController) async {
        let settings = KeyboardSettings.shared
        let url = URL(fileURLWithPath: tape)
        let game = "tape:" + url.standardizedFileURL.path
        defer { settings.removeAllMappings(game: game) }
        settings.setMapping(keyCode: 0x0C, macKeyName: "Q", to: .digit9, game: game)
        machine.insertTape(url, load: false)
        try? await Task.sleep(for: .milliseconds(300))
        await pressThroughWindow([(0x0C, "q")])
        machine.ejectTape()
        try? await Task.sleep(for: .milliseconds(300))
        await pressThroughWindow([(0x0C, "q"), (0x24, "\r")])
    }

    /// Each window is made key first, so it looks active.
    static func captureWindows(to directory: URL, name: String) async {
        NSApp.activate()
        for window in NSApp.windows where window.isVisible {
            window.makeKeyAndOrderFront(nil)
            try? await Task.sleep(for: .milliseconds(400))
            guard let frameView = window.contentView?.superview,
                  let rep = frameView.bitmapImageRepForCachingDisplay(in: frameView.bounds) else { continue }
            frameView.cacheDisplay(in: frameView.bounds, to: rep)
            let suffix: String
            if let emulator = emulatorView(in: frameView) {
                suffix = "main"
                drawPicture(of: emulator, into: rep, frameView: frameView)
            } else if !window.title.isEmpty {
                suffix = window.title.lowercased().replacingOccurrences(of: " ", with: "-")
            } else if window.sheetParent != nil {
                suffix = "sheet"
            } else {
                continue
            }
            try? rep.representation(using: .png, properties: [:])?
                .write(to: directory.appendingPathComponent("\(name)-\(suffix).png"))
        }
    }

    private static func emulatorView(in view: NSView) -> EmulatorNSView? {
        if let view = view as? EmulatorNSView { return view }
        for subview in view.subviews {
            if let found = emulatorView(in: subview) { return found }
        }
        return nil
    }

    /// Draws the emulator's picture, rendered as the view draws it, over
    /// the view's place in the cached window.
    private static func drawPicture(of view: EmulatorNSView, into rep: NSBitmapImageRep, frameView: NSView) {
        let scale = view.window?.backingScaleFactor ?? 2
        guard let renderer = view.renderer,
              let image = renderer.renderImage(width: Int(view.bounds.width * scale), height: Int(view.bounds.height * scale)),
              let context = NSGraphicsContext(bitmapImageRep: rep) else { return }
        let rect = frameView.convert(view.bounds, from: view)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        NSImage(cgImage: image, size: rect.size).draw(in: rect)
        NSGraphicsContext.restoreGraphicsState()
    }
}
