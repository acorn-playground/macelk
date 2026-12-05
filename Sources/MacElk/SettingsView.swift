import AppKit
import ElkCore
import ElkHost
import SwiftUI

struct SettingsView: View {
    /// The tab showing (Controls for This Game opens Keyboard).
    @AppStorage(SettingsView.tabKey) private var tab = "general"
    static let tabKey = "MacElkSettingsTab"

    var body: some View {
        TabView(selection: $tab) {
            GeneralSettingsView()
                .tabItem { Label("General", systemImage: "gearshape") }
                .tag("general")
            DisplaySettingsView()
                .tabItem { Label("Display", systemImage: "tv") }
                .tag("display")
            KeyboardSettingsView()
                .tabItem { Label("Keyboard", systemImage: "keyboard") }
                .tag("keyboard")
            GamepadSettingsView()
                .tabItem { Label("Gamepad", systemImage: "gamecontroller") }
                .tag("gamepad")
            AgentSettingsView()
                .tabItem { Label("Agents", systemImage: "sparkles") }
                .tag("agents")
        }
        .frame(width: 520, height: 460)
    }
}

/// What MacElk opens with.
struct GeneralSettingsView: View {
    @AppStorage(LaunchScreen.defaultsKey) private var launchScreen = LaunchScreen.preference

    var body: some View {
        Form {
            Section {
                Picker("When MacElk opens, show", selection: $launchScreen) {
                    ForEach(LaunchScreen.allCases) { screen in
                        Text(screen.title).tag(screen)
                    }
                }
                .pickerStyle(.radioGroup)
                Text("The welcome screen leads to everything: an Electron, the Game Library, its software and its expansions. With it, closing your last window brings it back, and closing it quits MacElk. Takes effect the next time MacElk opens; Window ▸ Welcome to MacElk shows the welcome screen any time, and Window ▸ Game Library (⇧⌘K) the Electron Top 20 and your own games.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .formStyle(.grouped)
    }
}

/// How the picture's drawn, for new windows (each window's View menu
/// changes its own, and these).
struct DisplaySettingsView: View {
    @AppStorage(DisplayStyle.defaultsKey) private var style = DisplayStyle.sharp
    @AppStorage(Monitor.defaultsKey) private var monitor = Monitor.colour

    var body: some View {
        Form {
            Section {
                Picker("Display", selection: $style) {
                    ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) }
                }
                .pickerStyle(.radioGroup)
                Picker("Monitor", selection: $monitor) {
                    ForEach(Monitor.allCases) { Text($0.name).tag($0) }
                }
                .pickerStyle(.radioGroup)
                Text("Sharp shows the Electron's pixels as they are; CRT draws a television's scanlines and glow. A green or amber monitor shows the picture as a monochrome monitor would. These apply to new windows; View changes the window in front.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .formStyle(.grouped)
    }
}

/// Whether AI agents can attach to the app (with `macelk-mcp --attach`),
/// and how to connect one.
struct AgentSettingsView: View {
    @AppStorage(AgentServer.enabledKey) private var enabled = true
    @Environment(\.openWindow) private var openWindow
    private let log = AgentLog.shared

    var body: some View {
        Form {
            Section {
                Toggle("Let AI agents drive the Electron", isOn: $enabled)
                    .onChange(of: enabled) { AgentServer.update() }
                Text("An agent such as Claude Code, connected with MacElk's MCP server (macelk-mcp --attach), drives the Electron in the window in front: typing, loading discs and tapes, reading the screen, taking screenshots and debugging. Only programs you run can connect: the socket is private to your account.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                LabeledContent("Status", value: status)
            }

            Section {
                HStack {
                    Button("Connect an AI Agent…") { openWindow(id: MCPSetupView.windowID) }
                    Button("Activity Log") { openWindow(id: AgentLogView.windowID) }
                }
                Text("Shows the command that adds MacElk to Claude Code or Codex (claude mcp add macelk -- …/macelk-mcp --attach).")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .formStyle(.grouped)
    }

    private var status: String {
        switch log.serverState {
        case .serving: log.connections == 0 ? "Ready, no agent connected" : log.connections == 1 ? "An agent is connected" : "\(log.connections) agents are connected"
        case .off: "Off"
        case .notStarted: "Not started"
        case .inUse: "Another copy of MacElk is serving agents"
        case .failed(let reason): "Not available: \(reason)"
        }
    }
}

struct KeyboardSettingsView: View {
    @State private var settings = KeyboardSettings.shared
    @State private var recorder: KeyRecorder?

    var body: some View {
        Form {
            Section {
                Picker("Keys", selection: $settings.mode) {
                    ForEach(KeyboardMode.allCases) { Text($0.name).tag($0) }
                }
                .pickerStyle(.radioGroup)
                Text(settings.mode == .physical
                     ? "Each Mac key is the Electron key in the same place: Shift-8 types “(” as on an Electron. Best for games."
                     : "Keys type what the Mac's layout says: Shift-8 types “*”. Best for typing. Control and the arrows still go by position.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Text("Option is FUNC (hold it with a letter for a BASIC keyword); F1 to F10 (with fn, on most Mac keyboards) are FUNC with 1 to 0; Caps Lock is CAPS LK; End or Tab is COPY; F12 is BREAK.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Section {
                GamePicker()
                if settings.mappings(for: game).isEmpty {
                    Text(game == nil
                         ? "No custom keys. Add one to put any Electron key on any Mac key (it takes priority in both modes)."
                         : "No keys for this game. Keys added here apply while it's in, on top of the keys for all games.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                ForEach(settings.mappings(for: game)) { mapping in
                    HStack {
                        Text(mapping.macKeyName)
                            .frame(minWidth: 120, alignment: .leading)
                        Image(systemName: "arrow.right")
                            .foregroundStyle(.secondary)
                        Picker("Electron key", selection: Binding(
                            get: { mapping.key },
                            set: { settings.setMapping(keyCode: mapping.keyCode, macKeyName: mapping.macKeyName, to: $0,
                                                       game: game) }
                        )) {
                            ForEach(ElkKey.named, id: \.key) { entry in
                                Text(entry.name).tag(entry.key)
                            }
                        }
                        .labelsHidden()
                        Button {
                            settings.removeMapping(keyCode: mapping.keyCode, game: game)
                        } label: {
                            Image(systemName: "minus.circle")
                        }
                        .buttonStyle(.borderless)
                        .help("Remove")
                    }
                }
            } header: {
                Text("Custom keys")
            } footer: {
                HStack {
                    if recorder != nil {
                        Text("Press the Mac key to map…")
                            .foregroundStyle(.secondary)
                        Button("Cancel") { stopRecording() }
                    } else {
                        Button("Add Mapping…") { startRecording() }
                    }
                    Spacer()
                    Button("Remove All") { settings.removeAllMappings(game: game) }
                        .disabled(settings.mappings(for: game).isEmpty)
                }
            }
        }
        .formStyle(.grouped)
        .onDisappear { stopRecording() }
    }

    /// The game whose keys are showing (nil: all games').
    private var game: String? { settings.editingGame }

    private func startRecording() {
        let game = game
        recorder = KeyRecorder { event in
            let name = KeyboardSettings.name(keyCode: event.keyCode, characters: event.charactersIgnoringModifiers)
            // Start from what the key does now, then let the user pick.
            let current = settings.translator(game: game).translate(keyCode: event.keyCode, characters: event.characters,
                                                                    modifiers: .init(event.modifierFlags))?.key ?? .space
            settings.setMapping(keyCode: event.keyCode, macKeyName: name, to: current, game: game)
            stopRecording()
        }
    }

    private func stopRecording() {
        recorder?.stop()
        recorder = nil
    }
}

struct GamepadSettingsView: View {
    @State private var settings = GamepadSettings.shared
    @State private var keyboard = KeyboardSettings.shared

    /// The game whose settings are showing (nil: all games').
    private var game: String? { keyboard.editingGame }

    var body: some View {
        let config = settings.config(for: game)
        let mode = settings.mapping(game: game).mode
        Form {
            Section {
                GamePicker()
                Picker("Controller is", selection: Binding(get: { config.mode }, set: { settings.setMode($0, game: game) })) {
                    if game != nil {
                        Text("As for all games (\(settings.config.mode?.name ?? "Joystick"))").tag(GamepadMode?.none)
                    }
                    ForEach(GamepadMode.allCases) { Text($0.name).tag(GamepadMode?.some($0)) }
                }
                Text(mode == .joystick
                     ? "The first controller is the Plus 1's joystick 0 and the second joystick 1: the d-pad or left stick moves it, and A or the right trigger fires. Other buttons press the keys below. (Without a Plus 1, use Keys.)"
                     : "Each button, and each direction of the d-pad and left stick, presses the key below.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            Section {
                ForEach(GamepadButton.allCases) { button in
                    HStack {
                        Text(button.name)
                            .fontWeight(settings.held.contains(button) ? .bold : .regular)
                            .frame(minWidth: 140, alignment: .leading)
                        Image(systemName: "arrow.right")
                            .foregroundStyle(.secondary)
                        if mode == .joystick && button.isJoystick {
                            Text("Joystick")
                                .foregroundStyle(.secondary)
                            Spacer()
                        } else {
                            Picker("Electron key", selection: Binding(
                                get: { config.key(for: button) },
                                set: { settings.setKey($0, for: button, game: game) }
                            )) {
                                if let game {
                                    let all = settings.mapping(game: nil).keys[button]
                                    Text("As for all games (\(all?.displayName ?? "None"))").tag(ElkKey?.none)
                                } else {
                                    Text("None").tag(ElkKey?.none)
                                }
                                ForEach(ElkKey.named, id: \.key) { entry in
                                    Text(entry.name).tag(ElkKey?.some(entry.key))
                                }
                            }
                            .labelsHidden()
                        }
                    }
                }
            } header: {
                Text("Buttons")
            } footer: {
                HStack {
                    Text("Press a button to see which it is.")
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button(game == nil ? "Reset" : "Use All Games' Settings") { settings.reset(game: game) }
                }
            }
        }
        .formStyle(.grouped)
    }
}

/// Which settings the keyboard and gamepad tabs show: all games', or a
/// game's own (`KeyboardSettings.editingGame`, shared by both).
struct GamePicker: View {
    @State private var settings = KeyboardSettings.shared

    var body: some View {
        Picker("For", selection: $settings.editingGame) {
            Text("All games").tag(String?.none)
            if !games.isEmpty {
                Divider()
            }
            ForEach(games, id: \.self) { game in
                Text(settings.name(of: game)).tag(String?.some(game))
            }
        }
    }

    /// Games to choose from: those in the machines now, those with settings
    /// of their own, and the one showing.
    private var games: [String] {
        let all = MachineController.all.values.compactMap(\.controlsID) + settings.gameMappings.keys
            + GamepadSettings.shared.gameConfigs.keys + [settings.editingGame].compactMap { $0 }
        return Set(all).sorted {
            settings.name(of: $0).localizedStandardCompare(settings.name(of: $1)) == .orderedAscending
        }
    }
}

/// Machine > Controls for This Game: the keyboard and gamepad settings,
/// showing those for what's in the machine.
struct GameControlsButton: View {
    let machine: MachineController?
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Button("Controls for This Game…") {
            let settings = KeyboardSettings.shared
            settings.noteName(machine?.controlsName, for: machine?.controlsID)
            settings.editingGame = machine?.controlsID
            UserDefaults.standard.set("keyboard", forKey: SettingsView.tabKey)
            openSettings()
        }
        .disabled(machine?.controlsID == nil)
    }
}

/// Captures the next key press (including modifier keys) in the app.
@MainActor
final class KeyRecorder {
    private var monitor: Any?

    init(onKey: @escaping (NSEvent) -> Void) {
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { event in
            // Modifier presses only: ignore their releases.
            if event.type == .flagsChanged && !Self.isPress(event) {
                return nil
            }
            onKey(event)
            return nil
        }
    }

    func stop() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
        }
        monitor = nil
    }

    private static func isPress(_ event: NSEvent) -> Bool {
        let flag: NSEvent.ModifierFlags = switch event.keyCode {
        case 0x38, 0x3C: .shift
        case 0x3B, 0x3E: .control
        case 0x3A, 0x3D: .option
        case 0x37, 0x36: .command
        case 0x39: .capsLock
        default: .function
        }
        return event.modifierFlags.contains(flag)
    }
}
