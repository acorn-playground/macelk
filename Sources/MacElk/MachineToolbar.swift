import ElkCore
import ElkHost
import SwiftUI

/// The window's toolbar: the common actions, and the machine's lights.
/// Customisable, and hidden with View > Hide Toolbar. (After MacBeeb's.)
struct MachineToolbar: CustomizableToolbarContent {
    let machine: MachineController

    var body: some CustomizableToolbarContent {
        ToolbarItem(id: "hardware", placement: .navigation) {
            Menu {
                HardwareMenuItems(machine: machine)
            } label: {
                Label("Hardware", systemImage: "cpu")
            }
            .help("What's plugged into the Electron (power cycles)")
        }

        ToolbarItem(id: "library") {
            GameLibraryToolbarButton()
        }

        ToolbarItem(id: "disc") {
            Menu {
                Button("Open and Boot Disc…") { machine.openDisc() }
                Button("Insert in Drive 0…") { machine.openDisc(drive: 0, boot: false) }
                Button("Insert in Drive 1…") { machine.openDisc(drive: 1, boot: false) }
                NewDiscMenu(machine: machine)
                Divider()
                Button("Eject Drive 0") { machine.ejectDisc(drive: 0) }
                    .disabled(machine.discNames[0] == nil)
                Button("Eject Drive 1") { machine.ejectDisc(drive: 1) }
                    .disabled(machine.discNames[1] == nil)
            } label: {
                Label("Disc", systemImage: "opticaldiscdrive")
            } primaryAction: {
                machine.openDisc()
            }
            .help("Open and boot a disc (fitting a Plus 3); hold for more")
        }

        ToolbarItem(id: "tape") {
            Menu {
                Button("Load Tape…") { machine.openTape() }
                Button("Rewind Tape") { machine.rewindTape() }
                    .disabled(machine.tapeName == nil)
                Button("Eject Tape") { machine.ejectTape() }
                    .disabled(machine.tapeName == nil)
            } label: {
                Label("Tape", systemImage: "recordingtape")
            } primaryAction: {
                machine.openTape()
            }
            .help("Load a tape; hold for more")
        }

        ToolbarItem(id: "break") {
            Button { machine.pressBreak() } label: {
                Label("Break", systemImage: "arrow.counterclockwise")
            }
            .help("Break")
        }

        ToolbarItem(id: "boot", showsByDefault: false) {
            Button { machine.shiftBreak() } label: {
                Label("Boot", systemImage: "arrow.counterclockwise.circle")
            }
            .help("Shift-Break: boot the disc in drive 0")
        }

        ToolbarItem(id: "power") {
            Button { machine.powerCycle() } label: {
                Label("Power Cycle", systemImage: "power")
            }
            .help("Switch off and on again")
        }

        ToolbarItem(id: "rewind") {
            Menu {
                Button("Back 1 Second") { machine.rewind(seconds: 1) }
                Button("Back 5 Seconds") { machine.rewind(seconds: 5) }
                Button("Back 30 Seconds") { machine.rewind(seconds: 30) }
                Divider()
                Button("Timeline…") { machine.showingTimeline = true }
            } label: {
                Label("Rewind", systemImage: "backward.fill")
            } primaryAction: {
                machine.rewind(seconds: 5)
            }
            .help("Go back 5 seconds; hold for more")
        }

        ToolbarItem(id: "pause") {
            Button { machine.togglePause() } label: {
                Label(machine.paused ? "Resume" : "Pause", systemImage: machine.paused ? "play.fill" : "pause.fill")
            }
            .help(machine.paused ? "Resume" : "Pause")
        }

        ToolbarItem(id: "debugger", showsByDefault: false) {
            Button { machine.debuggerRequested = true } label: {
                Label("Debugger", systemImage: "ladybug")
            }
            .help("Open the debugger (⌥⌘D)")
        }

        ToolbarItem(id: "speed") {
            Toggle(isOn: Binding(get: { !machine.speedLimited }, set: { _ in machine.toggleSpeedLimit() })) {
                Label("Full Speed", systemImage: "hare")
            }
            .help("Run as fast as possible")
        }

        ToolbarItem(id: "screenshot", showsByDefault: false) {
            Button { machine.saveScreenshot() } label: {
                Label("Screenshot", systemImage: "camera")
            }
            .help("Save a screenshot")
        }

        ToolbarItem(id: "record", showsByDefault: false) {
            Button { machine.toggleRecording() } label: {
                Label(machine.recordingURL == nil ? "Record" : "Stop Recording",
                      systemImage: machine.recordingURL == nil ? "record.circle" : "stop.circle.fill")
                    .foregroundStyle(machine.recordingURL == nil ? Color.primary : Color.red)
            }
            .help(machine.recordingURL == nil ? "Record a video" : "Stop recording")
        }

        ToolbarItem(id: "state") {
            Menu {
                Button("Save State…") { machine.saveState() }
                Button("Load State…") { machine.loadState() }
            } label: {
                Label("Save State", systemImage: "square.and.arrow.down.on.square")
            } primaryAction: {
                machine.saveState()
            }
            .help("Save the machine's state; hold to load one")
        }

        ToolbarItem(id: "display", showsByDefault: false) {
            Menu {
                Picker("Display", selection: Binding(get: { machine.displayStyle }, set: { machine.displayStyle = $0 })) {
                    ForEach(DisplayStyle.allCases) { Text($0.name).tag($0) }
                }
                .pickerStyle(.inline)
                Picker("Monitor", selection: Binding(get: { machine.monitor }, set: { machine.monitor = $0 })) {
                    ForEach(Monitor.allCases) { Text($0.name).tag($0) }
                }
                .pickerStyle(.inline)
            } label: {
                Label("Display", systemImage: "tv")
            }
            .help("Display style and monitor")
        }

        ToolbarItem(id: "keyboard", showsByDefault: false) {
            Menu {
                Picker("Keyboard", selection: Binding(get: { KeyboardSettings.shared.mode },
                                                      set: { KeyboardSettings.shared.mode = $0 })) {
                    ForEach(KeyboardMode.allCases) { Text($0.name).tag($0) }
                }
                .pickerStyle(.inline)
                Divider()
                SettingsLink { Text("Keyboard Settings…") }
            } label: {
                Label("Keyboard", systemImage: "keyboard")
            }
            .help("Keyboard layout")
        }

        ToolbarItem(id: "lights", placement: .primaryAction) {
            MachineLights(lights: machine.lights,
                          plus3: machine.setup.plus3 != nil || MachineSetup.Cartridge.hasDiscInterface(machine.setup))
        }
    }
}

/// File > New Disc and the toolbar's: a blank disc of each kind the Plus 3
/// can use, in drive 0 or 1.
struct NewDiscMenu: View {
    let machine: MachineController?

    var body: some View {
        Menu("New Disc") {
            ForEach([0, 1], id: \.self) { drive in
                Section("In Drive \(drive)") {
                    ForEach([BlankDisc.adfsS, .adfsM, .adfsL, .dfs40, .dfs80], id: \.self) { kind in
                        Button("\(kind.name)…") { machine?.newDisc(drive: drive, kind: kind) }
                    }
                }
            }
        }
        .disabled(machine == nil)
    }
}

/// The Electron's caps lock LED, the cassette motor's relay and the Plus
/// 3's drive light.
struct MachineLights: View {
    let lights: Electron.Lights
    let plus3: Bool

    var body: some View {
        HStack(spacing: 10) {
            light("CAPS", lights.capsLock, .red)
            light("TAPE", lights.cassetteMotor, .red)
            // Always there, so the item keeps its width (a toolbar item
            // that grows goes to the overflow menu); faint without a Plus 3.
            light("DISC", lights.disc, .orange)
                .opacity(plus3 ? 1 : 0.35)
        }
        .padding(.horizontal, 6)
        .help(plus3 ? "Caps lock, cassette motor, disc drive" : "Caps lock, cassette motor")
    }

    private func light(_ label: String, _ on: Bool, _ colour: Color) -> some View {
        VStack(spacing: 2) {
            Circle()
                .fill(on ? colour : Color.secondary.opacity(0.25))
                .shadow(color: on ? colour.opacity(0.8) : .clear, radius: 3)
                .frame(width: 7, height: 7)
            Text(label)
                .font(.system(size: 8, weight: .medium))
                .foregroundStyle(.secondary)
        }
        .accessibilityElement()
        .accessibilityLabel("\(label) light \(on ? "on" : "off")")
    }
}

/// Opens the Game Library.
private struct GameLibraryToolbarButton: View {
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button { openWindow(id: BookshelfView.windowID) } label: {
            Label("Game Library", systemImage: "books.vertical")
        }
        .help("The Game Library: the Electron Top 20, ready to play, and your own games (⇧⌘K)")
    }
}
