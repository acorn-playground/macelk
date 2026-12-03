import ElkCore
import SwiftUI

/// The Machine menu's and toolbar's hardware choices: quick changes, and
/// the hardware window for the rest.
struct HardwareMenuItems: View {
    let machine: MachineController?

    var body: some View {
        Picker("Memory", selection: binding(\.memory)) {
            ForEach(Electron.MemoryUpgrade.allCases, id: \.self) { Text($0.displayName).tag($0) }
        }
        Toggle("Plus 1", isOn: binding(\.plus1))
        Toggle("Sound Expansion (in the Plus 1)", isOn: Binding(
            get: { machine?.setup.cartridges.contains(.soundExpansion) ?? false },
            set: { on in
                guard let machine else { return }
                var new = machine.setup
                if on {
                    new.plus1 = true
                    let slot = new.cartridges.firstIndex { $0 == nil } ?? 0
                    new.cartridges[slot] = .soundExpansion
                } else {
                    new.cartridges = new.cartridges.map { $0 == .soundExpansion ? nil : $0 }
                }
                machine.use(new)
            }))
        Picker("Plus 3", selection: binding(\.plus3)) {
            Text("None").tag(Electron.DiscFilingSystem?.none)
            ForEach(Electron.DiscFilingSystem.allCases, id: \.self) {
                Text($0.displayName).tag(Electron.DiscFilingSystem?.some($0))
            }
        }
        Divider()
        Button("Hardware…") { machine?.hardwareRequested = true }
            .keyboardShortcut("e", modifiers: [.command, .option])
    }

    private func binding<Value>(_ path: WritableKeyPath<MachineSetup, Value>) -> Binding<Value> {
        Binding(get: { (machine?.setup ?? MachineSetup())[keyPath: path] },
                set: { value in
                    guard let machine else { return }
                    var new = machine.setup
                    new[keyPath: path] = value
                    machine.use(new)
                })
    }
}

/// The hardware window: everything that plugs into the Electron, with what
/// each is. Changes power cycle the machine (discs and tape stay in).
struct HardwareView: View {
    static let windowID = "hardware"
    let machine: MachineController

    var body: some View {
        Form {
            Section {
                Picker("Upgrade", selection: binding(\.memory)) {
                    ForEach(Electron.MemoryUpgrade.allCases, id: \.self) { Text($0.displayName).tag($0) }
                }
                Text(machine.setup.memory.detail)
                    .font(.callout).foregroundStyle(.secondary)
            } header: {
                Text("Memory")
            }

            Section {
                Toggle("Plus 1", isOn: binding(\.plus1))
                Text("Acorn’s Plus 1: two cartridge slots, a joystick port (game controllers are its joysticks) and a printer port. ACP’s RAM cartridges take ROM images, written in by their utilities or a program of your own; the battery-backed one keeps them. The Tube cartridge needs its host ROM, and the disc interfaces (two 5¼-inch drives each) their DFS ROMs, which you supply. With a disc interface and no Plus 3, opening a disc puts it in the interface’s drive.")
                    .font(.callout).foregroundStyle(.secondary)
                if machine.setup.plus1 {
                    slot(0, "Front slot")
                    slot(1, "Rear slot")
                }
            } header: {
                Text("Plus 1")
            }

            Section {
                Picker("Interface", selection: binding(\.joystickInterface)) {
                    Text("None").tag(Electron.JoystickInterface?.none)
                    ForEach(Electron.JoystickInterface.allCases, id: \.self) {
                        Text($0.displayName).tag(Electron.JoystickInterface?.some($0))
                    }
                }
                Text("First Byte’s interface: one Atari-style joystick, for the many games that read it. The first game controller is its joystick.")
                    .font(.callout).foregroundStyle(.secondary)
            } header: {
                Text("Joystick Interface")
            }

            Section {
                Picker("Interface", selection: binding(\.printerInterface)) {
                    Text("None").tag(Electron.PrinterInterface?.none)
                    ForEach(Electron.PrinterInterface.allCases, id: \.self) {
                        Text($0.displayName).tag(Electron.PrinterInterface?.some($0))
                    }
                }
                Text("First Byte’s Centronics port, at the Plus 1’s printer port’s address, for its printer driver (or your own): what’s printed goes to the Print Centre. The Electron’s OS has no printer driver of its own.")
                    .font(.callout).foregroundStyle(.secondary)
            } header: {
                Text("Printer Interface")
            }

            Section {
                ForEach(Array(machine.setup.romBox.enumerated()), id: \.offset) { index, socket in
                    LabeledContent {
                        HStack {
                            Text(socket.name)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Button {
                                var new = machine.setup
                                new.romBox.remove(at: index)
                                machine.use(new)
                            } label: {
                                Image(systemName: "minus.circle.fill")
                            }
                            .buttonStyle(.borderless)
                            .help("Remove")
                        }
                    } label: {
                        Text("Page \(socket.page)")
                    }
                }
                HStack {
                    Menu("Add ROM") {
                        ForEach(freePages, id: \.self) { page in
                            Button("In Page \(page)…") { addROM(page) }
                        }
                    }
                    .fixedSize()
                    Menu("Add RAM") {
                        ForEach(freePages, id: \.self) { page in
                            Button("In Page \(page)") {
                                var new = machine.setup
                                new.romBox.append(MachineSetup.Socket(page: page, path: nil))
                                machine.use(new)
                            }
                        }
                    }
                    .fixedSize()
                }
                .disabled(freePages.isEmpty)
                Text("Sockets for sideways ROMs (8K or 16K images) and RAM, as Slogger’s ROMBox has. Higher pages are offered to the OS first. The Plus 1 uses page 12 and its slots 0 to 3; the Plus 3, 4 (and 3 for the DFS).")
                    .font(.callout).foregroundStyle(.secondary)
            } header: {
                Text("ROMBox")
            }

            Section {
                Picker("Filing systems", selection: binding(\.plus3)) {
                    Text("Not fitted").tag(Electron.DiscFilingSystem?.none)
                    ForEach(Electron.DiscFilingSystem.allCases, id: \.self) {
                        Text($0.displayName).tag(Electron.DiscFilingSystem?.some($0))
                    }
                }
                Text("Acorn’s Plus 3: a 1770 disc controller and 3½-inch drives, with ADFS. ACP’s 1770 DFS reads and writes BBC Micro DFS discs too. Opening a disc fits one.")
                    .font(.callout).foregroundStyle(.secondary)
            } header: {
                Text("Plus 3")
            }
        }
        .formStyle(.grouped)
        .frame(minWidth: 480, minHeight: 520)
        .navigationTitle("Hardware")
    }

    private func slot(_ index: Int, _ label: String) -> some View {
        LabeledContent(label) {
            Menu(machine.setup.cartridges[index]?.name ?? "Empty") {
                Button("Empty") { setCartridge(nil, index) }
                Button("Sound Expansion") { setCartridge(.soundExpansion, index) }
                Button("Advanced Battery-backed RAM") { setCartridge(.batteryBackedRAM, index) }
                Button("Advanced Quarter Meg RAM") { setCartridge(.quarterMegRAM, index) }
                Button("Tube + 6502 Second Processor…") {
                    Platform.chooseFiles(.rom, message: "Choose the Electron Tube host ROM (elk-tube-1.21.rom, 8K): the cartridge’s own ROM, which MacElk doesn’t include") { urls in
                        guard let url = urls.first else { return }
                        setCartridge(.tube(hostROMPath: url.path), index)
                    }
                }
                Menu("Disc Interface") {
                    ForEach(DiscCartridge.Model.allCases, id: \.self) { model in
                        Button("\(model.displayName)…") {
                            Platform.chooseFiles(.rom, message: "Choose the \(model.displayName)’s DFS ROM (8K, 16K, or 32K for both pages), which MacElk doesn’t include") { urls in
                                guard let url = urls.first else { return }
                                setCartridge(.disc(model, romPath: url.path), index)
                            }
                        }
                    }
                }
                Button("Mega Games Cartridge…") {
                    Platform.chooseFiles(.rom, message: "Choose the Mega Games Cartridge’s flash image (up to 4MB)") { urls in
                        guard let url = urls.first else { return }
                        setCartridge(.megaGames(path: url.path), index)
                    }
                }
                Button("ElkSD-Plus 1…") {
                    Platform.chooseFiles(.rom, message: "Choose the ElkSD-Plus 1’s ROM (MMFS for the ElkSD), which MacElk doesn’t include") { urls in
                        guard let rom = urls.first else { return }
                        Platform.chooseFiles(.any, message: "Choose the SD card image (MMFS’s BEEB.MMB on a FAT card, as a raw image). It’s written to as the Electron writes.") { urls in
                            guard let card = urls.first else { return }
                            setCartridge(.elkSD(romPath: rom.path, cardPath: card.path), index)
                        }
                    }
                }
                Button("Click…") {
                    Platform.chooseFiles(.rom, message: "Choose Slogger Click’s ROM image (up to 32K)") { urls in
                        guard let url = urls.first else { return }
                        setCartridge(.click(romPath: url.path), index)
                    }
                }
                Button("Stop Press 64…") {
                    Platform.chooseFiles(.rom, message: "Choose Stop Press 64’s ROM image (its 16K pages, one after another)") { urls in
                        guard let url = urls.first else { return }
                        setCartridge(.stopPress64(path: url.path), index)
                    }
                }
                Divider()
                Button("ROM Cartridge…") {
                    Platform.chooseFiles(.rom, message: "Choose a cartridge's ROM image (8K, 16K, or 32K for both halves)") { urls in
                        guard let url = urls.first else { return }
                        setCartridge(.rom(path: url.path), index)
                    }
                }
            }
            .fixedSize()
        }
    }

    /// Pages no ROMBox socket has yet.
    private var freePages: [UInt8] {
        let used = Set(machine.setup.romBox.map(\.page))
        return MachineSetup.socketPages.filter { !used.contains($0) }
    }

    private func addROM(_ page: UInt8) {
        Platform.chooseFiles(.rom, message: "Choose a sideways ROM image (8K or 16K) for page \(page)") { urls in
            guard let url = urls.first else { return }
            var new = machine.setup
            new.romBox.append(MachineSetup.Socket(page: page, path: url.path))
            machine.use(new)
        }
    }

    private func setCartridge(_ cartridge: MachineSetup.Cartridge?, _ index: Int) {
        var new = machine.setup
        new.cartridges[index] = cartridge
        machine.use(new)
    }

    private func binding<Value>(_ path: WritableKeyPath<MachineSetup, Value>) -> Binding<Value> {
        Binding(get: { machine.setup[keyPath: path] },
                set: { value in
                    var new = machine.setup
                    new[keyPath: path] = value
                    machine.use(new)
                })
    }
}
