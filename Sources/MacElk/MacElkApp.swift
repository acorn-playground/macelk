import AppKit
import ElkCore
import SwiftUI

@main
struct MacElkApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @FocusedValue(MachineController.self) private var machine

    var body: some Scene {
        WindowGroup("Acorn Electron", id: MachineWindow.windowID) {
            MachineWindow()
        }
        // Only when Settings ▸ General ▸ When MacElk opens says an Electron
        // (otherwise it's the welcome screen).
        .defaultLaunchBehavior(LaunchScreen.atLaunch == .machine ? .automatic : .suppressed)
        .restorationBehavior(LaunchScreen.atLaunch == .machine ? .automatic : .disabled)
        .defaultSize(width: 960, height: 768)
        .commands {
            CommandGroup(replacing: .appInfo) {
                Button("About MacElk") { AboutPanel.show() }
            }
            CommandGroup(after: .appInfo) {
                Button("Check for Updates…") { Updates.shared.checkForUpdates() }
                    .disabled(!Updates.shared.isAvailable)
            }
            CommandGroup(replacing: .help) {
                WhatsNewMenuItem()
            }
            CommandGroup(replacing: .newItem) {
                NewMachineMenuItem()
                Divider()
                Button("Open Disc…") { machine?.openDisc() }
                    .keyboardShortcut("o")
                    .disabled(machine == nil)
                Menu("Open Recent Disc") {
                    ForEach(RecentDiscs.shared.urls, id: \.self) { url in
                        Button(url.lastPathComponent) { machine?.openRecentDisc(url) }
                            .help(url.path)
                    }
                    if !RecentDiscs.shared.urls.isEmpty {
                        Divider()
                    }
                    Button("Clear Menu") { RecentDiscs.shared.clear() }
                        .disabled(RecentDiscs.shared.urls.isEmpty)
                }
                .disabled(machine == nil)
                Button("Insert Disc in Drive 0…") { machine?.openDisc(drive: 0, boot: false) }
                    .keyboardShortcut("o", modifiers: [.command, .option])
                    .disabled(machine == nil)
                Button("Insert Disc in Drive 1…") { machine?.openDisc(drive: 1, boot: false) }
                    .disabled(machine == nil)
                NewDiscMenu(machine: machine)
                Divider()
                Button("Eject Drive 0") { machine?.ejectDisc(drive: 0) }
                    .disabled(machine?.discNames[0] == nil)
                Button("Eject Drive 1") { machine?.ejectDisc(drive: 1) }
                    .disabled(machine?.discNames[1] == nil)
                Divider()
                Button("Load Tape…") { machine?.openTape() }
                    .keyboardShortcut("t", modifiers: [.command, .option])
                    .disabled(machine == nil)
                Button("Rewind Tape") { machine?.rewindTape() }
                    .disabled(machine?.tapeName == nil)
                Button("Eject Tape") { machine?.ejectTape() }
                    .disabled(machine?.tapeName == nil)
                Button(machine?.recordingTape == true ? "Stop Recording Tape…" : "Record Tape") {
                    machine?.toggleTapeRecording()
                }
                .help("Records what's SAVEd to the cassette, to save as a UEF file")
                .disabled(machine == nil)
                Divider()
                Button("Save Screenshot…") { machine?.saveScreenshot() }
                    .keyboardShortcut("s")
                    .disabled(machine == nil)
                Divider()
                Button("Save State…") { machine?.saveState() }
                    .keyboardShortcut("s", modifiers: [.command, .shift])
                    .disabled(machine == nil)
                Button("Load State…") { machine?.loadState() }
                    .keyboardShortcut("l", modifiers: [.command, .shift])
                    .disabled(machine == nil)
                Divider()
                // Not F5/F6 alone (the Electron's keys) or ⌘F5 (VoiceOver).
                Button("Quick Save") { machine?.quickSave() }
                    .keyboardShortcut(KeyEquivalent(Character(UnicodeScalar(NSF6FunctionKey)!)), modifiers: [.command, .shift])
                    .disabled(machine?.snapshotOwner == nil || machine?.snapshotBusy == true)
                    .help("Saves the Game Library game that's playing exactly as it is; the last five are kept")
                Button("Quick Load") { machine?.quickLoad() }
                    .keyboardShortcut(KeyEquivalent(Character(UnicodeScalar(NSF5FunctionKey)!)), modifiers: [.command, .shift])
                    .disabled(machine?.snapshotHistory.isEmpty ?? true || machine?.snapshotBusy == true)
                    .help("Goes back to the game's newest quick save")
                Menu("Snapshots") {
                    if let machine, let owner = machine.snapshotOwner {
                        if machine.snapshotHistory.isEmpty {
                            Text("No snapshots of \(owner.title) yet")
                        }
                        ForEach(Array(machine.snapshotHistory.enumerated()), id: \.element.id) { index, snapshot in
                            Button("\(index + 1). \(snapshot.created.formatted(date: .abbreviated, time: .standard))") {
                                machine.quickLoad(snapshot)
                            }
                        }
                    } else {
                        Text("Play a game from the Game Library to take snapshots")
                    }
                }
                .disabled(machine == nil)
                Divider()
                Button(machine?.recordingURL == nil ? "Start Recording…" : "Stop Recording") { machine?.toggleRecording() }
                    .keyboardShortcut("r", modifiers: [.command, .option])
                    .disabled(machine == nil)
            }
            CommandGroup(replacing: .pasteboard) {
                // In a text field, the usual editing; at an Electron, copy
                // its screen and paste text into it.
                Button("Cut") { TextEditing.send(#selector(NSText.cut(_:))) }
                    .keyboardShortcut("x")
                Button("Copy") {
                    if TextEditing.active { TextEditing.send(#selector(NSText.copy(_:))) } else { machine?.copyScreenshot() }
                }
                .keyboardShortcut("c")
                Button("Paste") {
                    if TextEditing.active { TextEditing.send(#selector(NSText.paste(_:))) } else { machine?.pasteText() }
                }
                .keyboardShortcut("v")
                Button("Select All") { TextEditing.send(#selector(NSText.selectAll(_:))) }
                    .keyboardShortcut("a")
                Divider()
                Button("Copy Screenshot") { machine?.copyScreenshot() }
                    .disabled(machine == nil)
                Button("Paste Text into Electron") { machine?.pasteText() }
                    .disabled(machine == nil)
            }
            CommandGroup(after: .toolbar) {
                Picker("Display", selection: Binding(
                    get: { machine?.displayStyle ?? DisplayStyle.saved },
                    set: { machine?.displayStyle = $0 }
                )) {
                    ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) }
                }
                .disabled(machine == nil)
                Picker("Monitor", selection: Binding(
                    get: { machine?.monitor ?? Monitor.saved },
                    set: { machine?.monitor = $0 }
                )) {
                    ForEach(Monitor.allCases) { Text($0.name).tag($0) }
                }
                .disabled(machine == nil)
                Menu("Zoom") {
                    ForEach(MachineController.zoomLevels, id: \.self) { level in
                        Toggle("\(Int(level * 100))%", isOn: Binding(get: { machine?.zoom == level },
                                                                    set: { _ in machine?.setZoom(level) }))
                    }
                }
                .disabled(machine == nil)
                Button("Actual Size") { machine?.setZoom(1) }
                    .keyboardShortcut("0")
                    .disabled(machine == nil)
                Button("Zoom In") { machine?.zoom(in: true) }
                    .keyboardShortcut("=")
                    .disabled(machine == nil)
                Button("Zoom Out") { machine?.zoom(in: false) }
                    .keyboardShortcut("-")
                    .disabled(machine == nil)
                Divider()
            }
            CommandMenu("Machine") {
                Button(machine?.paused == true ? "Resume" : "Pause") { machine?.togglePause() }
                    .keyboardShortcut("p")
                    .disabled(machine == nil)
                Button(machine?.speedLimited == false ? "Normal Speed" : "Full Speed") { machine?.toggleSpeedLimit() }
                    .keyboardShortcut("f", modifiers: [.command, .option])
                    .disabled(machine == nil)
                Divider()
                Button("Break") { machine?.pressBreak() }
                    .keyboardShortcut("b", modifiers: [.command])
                    .disabled(machine == nil)
                Button("Shift-Break (Boot)") { machine?.shiftBreak() }
                    .keyboardShortcut("b", modifiers: [.command, .shift])
                    .disabled(machine == nil)
                Button("Ctrl-Break (Hard Reset)") { machine?.ctrlBreak() }
                    .keyboardShortcut("b", modifiers: [.command, .control])
                    .disabled(machine == nil)
                Button("Press Click Button") { machine?.pressClickButton() }
                    .keyboardShortcut("k", modifiers: [.command, .option])
                    .disabled(machine?.hasClick != true)
                Button("Power Cycle") { machine?.powerCycle() }
                    .keyboardShortcut("r", modifiers: [.command, .shift])
                    .disabled(machine == nil)
                Divider()
                Button("Rewind 5 Seconds") { machine?.rewind(seconds: 5) }
                    .keyboardShortcut(.leftArrow, modifiers: [.command, .option])
                    .disabled(machine == nil)
                Button("Rewind Timeline…") { machine?.showingTimeline = true }
                    .keyboardShortcut(.leftArrow, modifiers: [.command, .option, .shift])
                    .disabled(machine == nil)
                Toggle("Fast Tape Loading", isOn: Binding(get: { machine?.fastTape ?? true },
                                                          set: { machine?.fastTape = $0 }))
                    .help("Full speed while the cassette motor runs")
                    .disabled(machine == nil)
                Toggle("Disc Drive Sounds", isOn: Binding(get: { machine?.discDriveSounds ?? true },
                                                          set: { machine?.discDriveSounds = $0 }))
                    .disabled(machine == nil)
                Divider()
                HardwareMenuItems(machine: machine)
                    .disabled(machine == nil)
                GameControlsButton(machine: machine)
                Divider()
                Button("Debugger…") { machine?.debuggerRequested = true }
                    .keyboardShortcut("d", modifiers: [.command, .option])
                    .disabled(machine == nil)
                Button("Continue from Debugger") { machine?.debugger.run(.continue) }
                    .disabled(machine?.debugStopped != true)
            }
            CommandMenu("MCP") {
                MCPMenu()
            }
        }

        WindowGroup("Hardware", id: HardwareView.windowID, for: UUID.self) { $id in
            if let id, let machine = MachineController.all[id] {
                HardwareView(machine: machine)
            }
        }
        .defaultSize(width: 520, height: 620)
        // Its machine is gone after a relaunch.
        .restorationBehavior(.disabled)

        WindowGroup("Debugger", id: DebuggerWindow.windowID, for: UUID.self) { $id in
            if let id, let machine = MachineController.all[id] {
                DebuggerWindow(model: machine.debugger, machineName: machine.title)
            }
        }
        .defaultSize(width: 1040, height: 740)
        // Its machine is gone after a relaunch.
        .restorationBehavior(.disabled)

        Window("Connect an AI Agent", id: MCPSetupView.windowID) {
            MCPSetupView()
        }
        .windowResizability(.contentSize)

        Window("MCP Activity", id: AgentLogView.windowID) {
            AgentLogView()
        }
        .defaultSize(width: 760, height: 520)

        Window(BookshelfView.title, id: BookshelfView.windowID) {
            BookshelfView()
                .showsWhatsNewOnLaunch()
        }
        .defaultSize(width: 1040, height: 780)
        .defaultLaunchBehavior(LaunchScreen.atLaunch == .games ? .presented : .suppressed)

        Window("Print Centre", id: PrintCentre.windowID) {
            PrintCentreWindow()
        }
        .defaultSize(width: 900, height: 700)
        .commands {
            CommandGroup(before: .windowList) {
                WelcomeMenuItem()
                BookshelfMenuItem()
                PrintCentreMenuItem()
                Divider()
            }
        }

        Window("Welcome to MacElk", id: WelcomeView.windowID) {
            WelcomeView()
                .showsWhatsNewOnLaunch()
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentSize)
        .restorationBehavior(.disabled)
        .defaultLaunchBehavior(LaunchScreen.atLaunch == .welcome ? .presented : .suppressed)

        // Opened by WhatsNew.shouldShowOnLaunch (once after an update) or the
        // Help menu, never at launch by itself.
        Window("What's New", id: WhatsNewView.windowID) {
            WhatsNewView()
        }
        .defaultSize(width: 520, height: 520)
        .restorationBehavior(.disabled)
        .defaultLaunchBehavior(.suppressed)

        Settings {
            SettingsView()
        }
    }
}

/// File > New Electron Window.
struct NewMachineMenuItem: View {
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button("New Electron Window") { openWindow(id: MachineWindow.windowID) }
            .keyboardShortcut("n", modifiers: [.command, .option])
    }
}

struct MachineWindow: View {
    static let windowID = "machine"
    @State private var machine = MachineController()

    var body: some View {
        MachineScreen(machine: machine)
            .showsWhatsNewOnLaunch()
            .task {
                // What the welcome screen or the Game Library opened it for.
                if let launch = MachineController.pendingLaunch {
                    MachineController.pendingLaunch = nil
                    MachineController.frontmost = machine
                    launch(machine)
                }
            }
    }
}

/// A machine's picture, menus and toolbar.
struct MachineScreen: View {
    @Bindable var machine: MachineController
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        EmulatorView(host: machine.host, style: machine.displayStyle, monitor: machine.monitor,
                     onZoom: { machine.pictureZoomed($0) },
                     keyboardGame: { [weak machine] in machine?.controlsID },
                     onBecomeKey: {
                         Joysticks.shared.machine = machine
                         MachineController.frontmost = machine
                     },
                     onClose: {
                         if MachineController.frontmost === machine {
                             MachineController.frontmost = nil
                         }
                         machine.shutDown()
                     })
            .overlay(alignment: .top) {
                if let toast = machine.toast {
                    Text(toast)
                        .font(.callout.weight(.medium))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(.regularMaterial, in: Capsule())
                        .padding(10)
                        .transition(.opacity)
                        .allowsHitTesting(false)
                        .accessibilityAddTraits(.updatesFrequently)
                }
            }
            .animation(.easeInOut(duration: 0.2), value: machine.toast)
            .frame(minWidth: 368, minHeight: 288)
            .background(.black)
            .focusedSceneValue(machine)
            .navigationTitle(title)
            .navigationSubtitle(machine.setup.expansions)
            .dropDestination(for: URL.self) { urls, _ in
                guard let url = urls.first else { return false }
                return machine.open(url)
            }
            .onOpenURL { url in
                _ = machine.open(url)
            }
            .onChange(of: machine.toast) {
                if let toast = machine.toast {
                    NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                                         userInfo: [.announcement: toast, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
                }
            }
            .onChange(of: PrintCentre.shared.arrivals) {
                if MachineController.frontmost === machine {
                    machine.showToast("Printing: Window ▸ Print Centre (⌥⌘P)")
                }
            }
            .onChange(of: machine.hardwareRequested) {
                if machine.hardwareRequested {
                    machine.hardwareRequested = false
                    openWindow(id: HardwareView.windowID, value: machine.id)
                }
            }
            .onChange(of: machine.debuggerRequested) {
                if machine.debuggerRequested {
                    machine.debuggerRequested = false
                    openWindow(id: DebuggerWindow.windowID, value: machine.id)
                }
            }
            .onChange(of: machine.windowRequested) {
                if let id = machine.windowRequested {
                    machine.windowRequested = nil
                    openWindow(id: id)
                }
            }
            .onChange(of: machine.settingsRequested) {
                if machine.settingsRequested {
                    machine.settingsRequested = false
                    openSettings()
                }
            }
            .sheet(isPresented: $machine.showingTimeline) {
                RewindSheet(machine: machine)
            }
            .toolbar(id: "machine") {
                MachineToolbar(machine: machine)
            }
            .toolbarRole(.editor)
    }

    private var title: String {
        var title = machine.title
        if machine.debugStopped {
            title += " (Stopped)"
        } else if machine.paused {
            title += " (Paused)"
        } else if machine.heldForAgent {
            title += " (Held by Agent)"
        }
        if machine.recordingURL != nil {
            title += " ● Recording"
        }
        return title
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        // Needed when run as a plain executable (swift run) rather than an
        // app bundle.
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
        // Clears out interrupted quick saves, and reads My Games.
        _ = GameLibrary.shared
        // Starts the background update checks.
        _ = Updates.shared
        WelcomeReturn.start()
    }

    /// With the welcome screen as the opening screen, closing the last
    /// window brings it back (WelcomeReturn), and closing it quits.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !WelcomeReturn.applies
    }

    /// The Dock icon clicked with no windows open: the welcome screen.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows: Bool) -> Bool {
        if !hasVisibleWindows && WelcomeReturn.applies {
            WelcomeReturn.open()
            return false
        }
        return true
    }
}

/// Text being edited in the key window, so Edit menu commands go to it
/// rather than to an Electron.
@MainActor
enum TextEditing {
    static var active: Bool {
        NSApp.keyWindow?.firstResponder is NSText
    }

    static func send(_ action: Selector) {
        NSApp.sendAction(action, to: nil, from: nil)
    }
}
