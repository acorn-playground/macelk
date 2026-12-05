import AppKit
import ElkCore
import ElkLibrary
import ElkROMs
import SwiftUI

/// The first thing MacElk shows (unless Settings says otherwise): a way
/// into an Electron, the Game Library and the expansions, and things worth
/// trying. After MacBeeb's.
struct WelcomeView: View {
    static let windowID = "welcome"
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @AppStorage(LaunchScreen.defaultsKey) private var launchScreen = LaunchScreen.preference

    var body: some View {
        VStack(alignment: .leading, spacing: 26) {
            hero
            HStack(alignment: .top, spacing: 18) {
                machineCard
                gamesCard
                expansionsCard
            }
            .fixedSize(horizontal: false, vertical: true)
            explore
            footer
        }
        .padding(.horizontal, 36)
        .padding(.top, 30)
        .padding(.bottom, 22)
        .frame(width: 1060)
        .background(WelcomeBackground())
        .preferredColorScheme(.dark)
    }

    /// Opens a window and puts this one away.
    private func go(_ action: () -> Void) {
        action()
        dismissWindow(id: Self.windowID)
    }

    /// Opens an Electron, and once it's up, does `then` with it.
    private func openElectron(then: ((MachineController) -> Void)? = nil) {
        MachineController.pendingLaunch = then
        openWindow(id: MachineWindow.windowID)
    }

    // MARK: Hero

    private var hero: some View {
        HStack(alignment: .center, spacing: 32) {
            VStack(alignment: .leading, spacing: 12) {
                Text("Welcome to")
                    .font(.title2.weight(.medium))
                    .foregroundStyle(.secondary)
                Text("MacElk")
                    .font(.system(size: 64, weight: .heavy, design: .rounded))
                    .foregroundStyle(LinearGradient(colors: [.white, Color(white: 0.78)], startPoint: .top, endPoint: .bottom))
                Text("The Acorn Electron, on your Mac. Switch one on and type, play its best games from the Game Library, plug in its expansions, and step through its 6502.")
                    .font(.title3)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: 470, alignment: .leading)
                KeyStripe()
                    .padding(.top, 4)
            }
            Spacer(minLength: 0)
            BootScreen()
                .frame(width: 400, height: 250)
        }
    }

    // MARK: The three ways in

    private var machineCard: some View {
        WelcomeCard(colour: .red, symbol: "keyboard", title: "Acorn Electron",
                    blurb: "Cycle-exact, from its ULA's slow RAM to its sound. Rewind any time, save its state, record what's on screen.") {
            Keyboard()
        } actions: {
            Button { go { openElectron() } } label: {
                Label("Switch On", systemImage: "power")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(.red)
            .controlSize(.large)
            .help("Open an Electron, set up as the last one was")
        }
    }

    private var gamesCard: some View {
        let recent = RecentDiscs.shared.urls.filter { FileManager.default.fileExists(atPath: $0.path) }
        return WelcomeCard(colour: .yellow, symbol: "books.vertical", title: "Game Library",
                           blurb: "The Electron Top 20, Elite, Repton, Chuckie Egg, Exile and more, with their box art and tapes, ready to play. Add your own, and keep your saves.") {
            CoverFan()
        } actions: {
            if !recent.isEmpty {
                WideMenu(title: "Open Recent Disc", items: recent.prefix(8).map { url in
                    (url.lastPathComponent, { go { openElectron { _ = $0.open(url) } } })
                })
            }
            Button(action: chooseSoftware) {
                Label("Open Tape, Disc or State…", systemImage: "folder")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.bordered)
            .controlSize(.large)
            .help("Opens it in a new Electron (you can drop one on an Electron's window too)")
            Button { go { openWindow(id: BookshelfView.windowID) } } label: {
                Label("Browse Games", systemImage: "gamecontroller")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(.orange)
            .controlSize(.large)
            .help("The Game Library: the Electron Top 20, as voted for by the retro community, and your own games")
        }
    }

    private func chooseSoftware() {
        Platform.chooseFiles(.media) { urls in
            guard let url = urls.first else { return }
            go { openElectron { _ = $0.open(url) } }
        }
    }

    private var expansionsCard: some View {
        WelcomeCard(colour: .cyan, symbol: "cpu", title: "Expansions",
                    blurb: "The Plus 1 and its cartridges, the Plus 3, memory upgrades, ROMBox, disc interfaces, the Tube and a second processor, and more.") {
            ExpansionChips()
        } actions: {
            Button { go { openElectron { $0.hardwareRequested = true } } } label: {
                Label("Choose Hardware…", systemImage: "slider.horizontal.3")
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .tint(.teal)
            .controlSize(.large)
            .help("Open an Electron and its Hardware window")
        }
    }

    // MARK: Explore

    private var explore: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Things to Try")
                .font(.headline)
                .foregroundStyle(.secondary)
            HStack(spacing: 12) {
                ExploreTile(symbol: "ladybug", colour: .green, title: "Step through the 6502",
                            detail: "Breakpoints and watchpoints") {
                    go { openElectron { $0.debuggerRequested = true } }
                }
                ExploreTile(symbol: "backward", colour: .purple, title: "Rewind time",
                            detail: "⌥⌘← goes back 5 seconds") {
                    go { openElectron() }
                }
                ExploreTile(symbol: "printer.dotmatrix", colour: .blue, title: "Print Centre",
                            detail: "What the Plus 1 has printed") {
                    go { openWindow(id: PrintCentre.windowID) }
                }
                ExploreTile(symbol: "brain", colour: .pink, title: "Let an AI drive",
                            detail: "Connect an agent with MCP") {
                    go { openWindow(id: MCPSetupView.windowID) }
                }
            }
        }
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: 10) {
            Text("When MacElk opens, show")
                .foregroundStyle(.secondary)
            Picker("When MacElk opens, show", selection: $launchScreen) {
                ForEach(LaunchScreen.allCases) { screen in
                    Text(screen.title).tag(screen)
                }
            }
            .labelsHidden()
            .fixedSize()
            Spacer()
            Text("Window ▸ Welcome to MacElk brings this back.")
                .font(.callout)
                .foregroundStyle(.tertiary)
        }
    }
}

// MARK: - Pieces

/// One of the three ways in: a picture, what it is, and how in.
private struct WelcomeCard<Art: View, Actions: View>: View {
    let colour: Color
    let symbol: String
    let title: String
    let blurb: String
    @ViewBuilder var art: Art
    @ViewBuilder var actions: Actions
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            art
                .frame(height: 132)
                .frame(maxWidth: .infinity)
                .clipShape(RoundedRectangle(cornerRadius: 12))
            HStack(spacing: 8) {
                Image(systemName: symbol)
                    .foregroundStyle(colour)
                Text(title)
                    .font(.title2.weight(.bold))
            }
            Text(blurb)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            VStack(spacing: 8) {
                actions
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background {
            RoundedRectangle(cornerRadius: 18)
                .fill(.white.opacity(hovering ? 0.085 : 0.055))
        }
        .overlay {
            RoundedRectangle(cornerRadius: 18)
                .strokeBorder(LinearGradient(colors: [colour.opacity(hovering ? 0.9 : 0.45), .white.opacity(0.06)],
                                             startPoint: .top, endPoint: .bottom), lineWidth: 1.5)
        }
        .shadow(color: colour.opacity(hovering ? 0.35 : 0.0), radius: 22)
        .scaleEffect(hovering ? 1.012 : 1)
        .animation(.snappy(duration: 0.2), value: hovering)
        .onHover { hovering = $0 }
    }
}

/// A smaller suggestion.
private struct ExploreTile: View {
    let symbol: String
    let colour: Color
    let title: String
    let detail: String
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: symbol)
                    .font(.title2)
                    .foregroundStyle(colour)
                    .frame(width: 30)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.callout.weight(.semibold))
                        .lineLimit(1)
                    Text(detail)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(12)
            .frame(maxWidth: .infinity)
            .background(.white.opacity(hovering ? 0.09 : 0.05), in: RoundedRectangle(cornerRadius: 12))
            .overlay {
                RoundedRectangle(cornerRadius: 12)
                    .strokeBorder(colour.opacity(hovering ? 0.7 : 0), lineWidth: 1.5)
            }
            .contentShape(RoundedRectangle(cornerRadius: 12))
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

/// The page behind it all: dark, with a warm glow of the Electron's case
/// and a cool one of its screen.
private struct WelcomeBackground: View {
    var body: some View {
        ZStack {
            Color(red: 0.055, green: 0.06, blue: 0.075)
            RadialGradient(colors: [Color.red.opacity(0.2), .clear], center: UnitPoint(x: 0.05, y: 0.0), startRadius: 0, endRadius: 520)
            RadialGradient(colors: [Color.cyan.opacity(0.14), .clear], center: UnitPoint(x: 1, y: 0.15), startRadius: 0, endRadius: 560)
            RadialGradient(colors: [Color(red: 0.95, green: 0.88, blue: 0.7).opacity(0.08), .clear],
                           center: UnitPoint(x: 0.5, y: 1.1), startRadius: 0, endRadius: 600)
        }
        .ignoresSafeArea()
    }
}

/// The Electron's keys, as a rule under the title: grey keys, with the red
/// of their FUNC legends.
private struct KeyStripe: View {
    var body: some View {
        HStack(spacing: 4) {
            ForEach(0..<7, id: \.self) { index in
                Capsule()
                    .fill(index == 3 ? AnyShapeStyle(Color.red.gradient) : AnyShapeStyle(Color(white: 0.55).gradient))
                    .frame(width: 34, height: 6)
            }
        }
        .accessibilityHidden(true)
    }
}

/// A cream Electron, its grey keys in rows.
private struct Keyboard: View {
    var body: some View {
        ZStack {
            LinearGradient(colors: [Color.red.opacity(0.32), Color.red.opacity(0.06)], startPoint: .topLeading, endPoint: .bottomTrailing)
            Canvas { g, size in
                let body = CGRect(x: size.width * 0.12, y: size.height * 0.22, width: size.width * 0.76, height: size.height * 0.56)
                g.fill(Path(roundedRect: body, cornerRadius: 8), with: .color(Color(red: 0.93, green: 0.89, blue: 0.79)))
                // The keys: four rows, and a space bar.
                let key = body.width / 16.5
                for row in 0..<4 {
                    let count = [14, 14, 13, 12][row]
                    let x0 = body.minX + key * (0.5 + Double(row) * 0.35)
                    for column in 0..<count {
                        let rect = CGRect(x: x0 + Double(column) * key * 1.08, y: body.minY + key * (0.45 + Double(row) * 1.08),
                                          width: key * 0.9, height: key * 0.9)
                        let red = row == 0 && column == 0
                        g.fill(Path(roundedRect: rect, cornerRadius: 2), with: .color(red ? Color(red: 0.75, green: 0.15, blue: 0.1) : Color(white: 0.38)))
                    }
                }
                let space = CGRect(x: body.midX - key * 3.5, y: body.minY + key * 4.85, width: key * 7, height: key * 0.8)
                g.fill(Path(roundedRect: space, cornerRadius: 2), with: .color(Color(white: 0.38)))
            }
            .shadow(color: .black.opacity(0.4), radius: 6, y: 3)
        }
        .accessibilityHidden(true)
    }
}

/// Some of the library's covers, fanned out.
private struct CoverFan: View {
    static let names = ["chuckie-egg", "repton", "elite", "exile", "citadel"]
    static let images: [NSImage] = names.compactMap { name in
        ElkLibrary.bundle.url(forResource: name, withExtension: "jpg", subdirectory: "Covers").flatMap(NSImage.init(contentsOf:))
    }

    var body: some View {
        ZStack {
            LinearGradient(colors: [Color.yellow.opacity(0.28), Color.orange.opacity(0.06)], startPoint: .topLeading, endPoint: .bottomTrailing)
            ZStack {
                ForEach(Array(Self.images.enumerated()), id: \.offset) { index, image in
                    let middle = Double(Self.images.count - 1) / 2
                    let place = Double(index) - middle
                    Image(nsImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                        .frame(width: 70, height: 96)
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                        .shadow(color: .black.opacity(0.5), radius: 6, y: 3)
                        .rotationEffect(.degrees(place * 9), anchor: .bottom)
                        .offset(x: place * 40, y: abs(place) * 7 + 10)
                }
            }
        }
        .accessibilityHidden(true)
    }
}

/// What plugs in, as chips.
private struct ExpansionChips: View {
    static let rows = [["Plus 1", "Plus 3", "ROMBox"], ["Turbo", "Master RAM Board", "Tube"], ["Sound Expansion", "ElkSD"]]

    var body: some View {
        ZStack {
            LinearGradient(colors: [Color.cyan.opacity(0.24), Color.blue.opacity(0.05)], startPoint: .topLeading, endPoint: .bottomTrailing)
            VStack(spacing: 6) {
                ForEach(Self.rows, id: \.self) { row in
                    HStack(spacing: 6) {
                        ForEach(row, id: \.self) { name in
                            Text(name)
                                .font(.caption.weight(.semibold))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(.black.opacity(0.35), in: Capsule())
                        }
                    }
                }
            }
        }
        .accessibilityHidden(true)
    }
}

/// An Electron's screen at power on, in its own font, typing things to try.
struct BootScreen: View {
    static let commands = ["CHAIN \"\"", "*CAT", "MODE 2", "PRINT \"HELLO\"", "*TAPE", "RUN", "LIST", "VDU 19,0,4;0;"]
    /// OS 1.00's font: 8 bytes a character from space.
    static let font: [UInt8] = Array(ElkROMs.data(.os100).prefix(96 * 8))
    /// The acorn the OS prints after "Acorn Electron" (as it is on the
    /// screen), drawn for U+E000.
    static let acorn: [UInt8] = [0x0C, 0x1E, 0x1E, 0x3F, 0x3F, 0x00, 0x3F, 0x1E]

    var body: some View {
        TimelineView(.animation(minimumInterval: 1 / 20)) { context in
            let time = context.date.timeIntervalSinceReferenceDate
            Canvas { g, size in
                let lines = lines(at: time)
                let columns = 19.0
                let pixel = floor(size.width * 0.86 / (columns * 8))
                let lineHeight = 8 * pixel * 1.5
                let origin = CGPoint(x: (size.width - columns * 8 * pixel) / 2,
                                     y: (size.height - Double(lines.count) * lineHeight) / 2)
                for (row, line) in lines.enumerated() {
                    for (column, character) in line.unicodeScalars.enumerated() {
                        draw(Int(character.value), at: CGPoint(x: origin.x + Double(column) * 8 * pixel,
                                                               y: origin.y + Double(row) * lineHeight),
                             pixel: pixel, in: &g)
                    }
                }
                // Scan lines.
                var y = 0.0
                while y < size.height {
                    g.fill(Path(CGRect(x: 0, y: y, width: size.width, height: 1)), with: .color(.black.opacity(0.22)))
                    y += 3
                }
            }
            .background(Color(red: 0.02, green: 0.02, blue: 0.03))
        }
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay {
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(.white.opacity(0.14), lineWidth: 1)
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 20).fill(Color(white: 0.16)).shadow(color: .black.opacity(0.6), radius: 18, y: 8))
        .shadow(color: .white.opacity(0.1), radius: 30)
        .accessibilityElement()
        .accessibilityLabel("An Acorn Electron's screen at power on: Acorn Electron, BASIC")
    }

    /// The start-up text, then a command being typed (a few seconds each),
    /// with the cursor flashing.
    private func lines(at time: Double) -> [String] {
        let period = 4.0
        let index = Int(time / period) % Self.commands.count
        let into = time.truncatingRemainder(dividingBy: period)
        let command = Self.commands[index]
        let typed = String(command.prefix(max(0, Int((into - 0.6) * 9))))
        let cursor = Int(time * 2.5) % 2 == 0 ? "_" : " "
        return ["Acorn Electron \u{E000}", "", "BASIC", "", ">" + typed + cursor]
            .map { String($0.prefix(19)) }
    }

    private func draw(_ character: Int, at point: CGPoint, pixel: Double, in g: inout GraphicsContext) {
        let glyph: ArraySlice<UInt8>
        if character == 0xE000 {
            glyph = Self.acorn[...]
        } else {
            guard (32..<128).contains(character) else { return }
            glyph = Self.font[(character - 32) * 8..<(character - 32) * 8 + 8]
        }
        var path = Path()
        for (row, bits) in glyph.enumerated() {
            for bit in 0..<8 where bits & (0x80 >> bit) != 0 {
                path.addRect(CGRect(x: point.x + Double(bit) * pixel, y: point.y + Double(row) * pixel, width: pixel, height: pixel))
            }
        }
        g.fill(path, with: .color(.white))
    }
}

/// Window > Welcome to MacElk.
struct WelcomeMenuItem: View {
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        // (Menus are made at launch: the way to open the welcome screen
        // when no window's left to do it.)
        let _ = WelcomeReturn.remember(openWindow)
        Button("Welcome to MacElk") { openWindow(id: WelcomeView.windowID) }
            .keyboardShortcut("1", modifiers: [.command, .shift])
    }
}

/// A menu that looks like the card's other buttons, as wide as they are: a
/// button that opens its menu where it was clicked.
private struct WideMenu: View {
    let title: String
    let items: [(String, () -> Void)]

    var body: some View {
        Button(action: show) {
            Text(title)
                .frame(maxWidth: .infinity)
                .overlay(alignment: .trailing) {
                    Image(systemName: "chevron.down")
                        .font(.caption.weight(.semibold))
                }
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
        .accessibilityAddTraits(.isButton)
        .accessibilityHint("Shows a menu")
    }

    @MainActor
    private func show() {
        let menu = NSMenu()
        let target = MenuTarget(items.map(\.1))
        for (index, item) in items.enumerated() {
            let entry = NSMenuItem(title: item.0, action: #selector(MenuTarget.choose(_:)), keyEquivalent: "")
            entry.target = target
            entry.tag = index
            menu.addItem(entry)
        }
        _ = withExtendedLifetime(target) {
            menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
        }
    }

    @MainActor
    private final class MenuTarget: NSObject {
        let actions: [() -> Void]

        init(_ actions: [() -> Void]) {
            self.actions = actions
        }

        @objc func choose(_ item: NSMenuItem) {
            if actions.indices.contains(item.tag) { actions[item.tag]() }
        }
    }
}

/// With the welcome screen as the opening screen, MacElk is a place to come
/// back to: closing the last other window brings the welcome screen back,
/// and closing that quits.
@MainActor
enum WelcomeReturn {
    private static var openWindow: OpenWindowAction?

    static var applies: Bool { LaunchScreen.preference == .welcome && !LaunchScreen.isCaptureRun }

    static func remember(_ action: OpenWindowAction) {
        openWindow = action
    }

    static func open() {
        openWindow?(id: WelcomeView.windowID)
    }

    static func start() {
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { note in
            let window = note.object as? NSWindow
            MainActor.assumeIsolated { closed(title: window?.title) }
        }
    }

    /// A window's closing: once it's gone (and any window it opened has
    /// appeared), if nothing's left, the welcome screen comes back, or if
    /// it was the welcome screen, MacElk quits.
    private static func closed(title: String?) {
        guard applies else { return }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(400))
            let open = NSApp.windows.contains { $0.isVisible && !($0 is NSPanel) && $0.styleMask.contains(.titled) }
            guard !open else { return }
            if title == "Welcome to MacElk" {
                NSApp.terminate(nil)
            } else {
                Self.open()
            }
        }
    }
}
