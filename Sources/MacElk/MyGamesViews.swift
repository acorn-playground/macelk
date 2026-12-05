import AppKit
import ElkCore
import ElkLibrary
import SwiftUI

// My Games: the user's own games on the bookshelf, from tapes, disc images
// and cover pictures dragged in (either first, or both at once). After
// MacBeeb's.

/// The details of a game being added or edited: what it's called, its
/// tape or disc and cover, the hardware it wants, and how it starts.
struct GameDetailsSheet: View {
    @State var draft: GameDraft
    @State private var library = GameLibrary.shared
    @State private var saving = false
    @State private var yearText = ""
    @State private var command = ""
    @State private var startChoice = StartChoice.load

    enum StartChoice: Hashable {
        case load, type, insertOnly
    }

    var body: some View {
        VStack(spacing: 0) {
            Form {
                Section {
                    HStack(alignment: .top, spacing: 16) {
                        coverWell
                        VStack(alignment: .leading, spacing: 8) {
                            TextField("Title", text: $draft.game.title, prompt: Text("Required"))
                            TextField("Publisher", text: optional(\.publisher), prompt: Text("Optional"))
                            TextField("Year", text: $yearText, prompt: Text("Optional"))
                        }
                    }
                }
                Section("Tape or Disc") {
                    mediaRow
                }
                Section("Hardware") {
                    Picker("Memory upgrade", selection: $draft.game.memory) {
                        ForEach(Electron.MemoryUpgrade.allCases, id: \.self) { memory in
                            Text(memory.displayName).tag(memory)
                        }
                    }
                    Toggle("Plus 1", isOn: $draft.game.plus1)
                        .help("Acorn's Plus 1: joysticks, a printer port and two cartridge slots")
                    Picker("Plus 3", selection: $draft.game.plus3) {
                        Text("None").tag(Electron.DiscFilingSystem?.none)
                        ForEach(Electron.DiscFilingSystem.allCases, id: \.self) { system in
                            Text(system.displayName).tag(Electron.DiscFilingSystem?.some(system))
                        }
                    }
                    if draft.mediaKind == .disc && draft.game.plus3 == nil {
                        Text("A disc needs a Plus 3: one is fitted when it’s played.")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Section("Starting") {
                    Picker("Start by", selection: $startChoice) {
                        Text(draft.mediaKind == .disc ? "Booting the disc (Shift-Break)" : "Typing CHAIN \"\"").tag(StartChoice.load)
                        Text("Typing a command").tag(StartChoice.type)
                        Text(draft.mediaKind == .disc ? "Just putting the disc in" : "Just putting the tape in").tag(StartChoice.insertOnly)
                    }
                    .pickerStyle(.radioGroup)
                    if startChoice == .type {
                        TextField("Command", text: $command, prompt: Text(draft.mediaKind == .disc ? "*RUN GAME" : "*RUN"))
                            .font(.system(.body, design: .monospaced))
                    }
                }
                Section("Notes") {
                    TextField("Notes", text: optional(\.notes), prompt: Text("Controls, tips, where it came from…"),
                              axis: .vertical)
                        .lineLimit(2...5)
                        .labelsHidden()
                }
            }
            .formStyle(.grouped)
            Divider()
            HStack {
                if !draft.hasMedia {
                    Text("You can add the tape or disc later: drop it on the game.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("Cancel", role: .cancel) {
                    library.cancel(draft)
                }
                .keyboardShortcut(.cancelAction)
                Button(draft.isNew ? "Add Game" : "Save") { save() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(draft.game.title.trimmingCharacters(in: .whitespaces).isEmpty || saving)
            }
            .padding(16)
        }
        .frame(width: 520, height: 680)
        .onAppear {
            yearText = draft.game.year.map(String.init) ?? ""
            switch draft.game.start {
            case .load: startChoice = .load
            case .insertOnly: startChoice = .insertOnly
            case .type(let text):
                startChoice = .type
                command = text
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            _ = take(urls)
        }
    }

    // MARK: Files

    private var coverWell: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 6)
                .strokeBorder(style: StrokeStyle(lineWidth: 1.5, dash: [5]))
                .foregroundStyle(.tertiary)
            if let url = draft.shownCover, let image = NSImage(contentsOf: url) {
                Image(nsImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .padding(4)
            } else {
                VStack(spacing: 4) {
                    Image(systemName: "photo")
                        .font(.title)
                    Text("Drop a cover")
                        .font(.caption)
                }
                .foregroundStyle(.secondary)
            }
        }
        .frame(width: 110, height: 150)
        .contentShape(Rectangle())
        .onTapGesture { chooseCover() }
        .help("Drop a picture here, or click to choose one")
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(draft.shownCover == nil ? "No cover. Choose a cover picture." : "Cover. Choose another picture.")
        .accessibilityAddTraits(.isButton)
    }

    @ViewBuilder private var mediaRow: some View {
        HStack {
            Image(systemName: draft.mediaKind == .disc ? "opticaldisc" : "recordingtape")
                .foregroundStyle(draft.hasMedia ? .primary : .tertiary)
            if let media = draft.media {
                Text(media.fileName)
            } else if draft.existingMediaName != nil {
                Text(draft.mediaKind == .disc ? "The game’s disc" : "The game’s tape")
            } else {
                Text("No tape or disc yet").foregroundStyle(.secondary)
            }
            Spacer()
            Button(draft.hasMedia ? "Replace…" : "Choose…") { chooseMedia() }
        }
    }

    private func chooseMedia() {
        Platform.chooseFiles(.tapesAndDiscs) { urls in
            _ = take(urls)
        }
    }

    private func chooseCover() {
        Platform.chooseFiles(.images) { urls in
            _ = take(urls)
        }
    }

    /// A tape, disc image or picture dropped on (or chosen in) the sheet.
    private func take(_ urls: [URL]) -> Bool {
        let mediaURL = urls.first(where: MyGames.isMediaName)
        let coverURL = urls.first(where: MyGames.isCoverName)
        guard mediaURL != nil || coverURL != nil else { return false }
        if let coverURL {
            do {
                _ = try MyGames.checkCover(at: coverURL)
                draft.newCover = coverURL
            } catch {
                Platform.showError(error)
            }
        }
        if let mediaURL {
            do {
                let media = try MyGames.readMedia(at: mediaURL)
                let hadMedia = draft.hasMedia
                draft.media = media
                // A cover-first game: its tape or disc says more about it.
                if draft.isNew && !hadMedia {
                    if draft.game.title.isEmpty
                        || draft.game.title == draft.newCover?.deletingPathExtension().lastPathComponent {
                        draft.game.title = media.suggestedTitle
                    }
                    draft.game.plus3 = media.suggestedPlus3 ?? draft.game.plus3
                }
            } catch {
                Platform.showError(error)
            }
        }
        return true
    }

    private func optional(_ keyPath: WritableKeyPath<PersonalGame, String?>) -> Binding<String> {
        Binding(get: { draft.game[keyPath: keyPath] ?? "" },
                set: { draft.game[keyPath: keyPath] = $0.isEmpty ? nil : $0 })
    }

    private func save() {
        draft.game.title = draft.game.title.trimmingCharacters(in: .whitespaces)
        draft.game.year = Int(yearText.trimmingCharacters(in: .whitespaces))
        draft.game.start = switch startChoice {
        case .load: .load
        case .insertOnly: .insertOnly
        case .type: .type(command)
        }
        saving = true
        let draft = draft
        Task {
            _ = await library.save(draft)
            saving = false
        }
    }
}

/// One of My Games on the shelf. Dropping a tape, disc or picture on it
/// gives it that tape, disc or cover.
struct PersonalTile: View {
    let game: PersonalGame
    let selected: Bool
    @State private var library = GameLibrary.shared
    @State private var targeted = false
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(spacing: 8) {
            PersonalCover(game: game)
                .frame(height: 210, alignment: .bottom)
                .frame(maxWidth: .infinity)
                .shadow(color: .black.opacity(0.35), radius: 6, y: 4)
            VStack(spacing: 2) {
                Text(game.title)
                    .font(.headline)
                    .lineLimit(1)
                Group {
                    if game.mediaFile == nil {
                        Label("No tape or disc: drop one here", systemImage: "recordingtape")
                            .foregroundStyle(.secondary)
                    } else if let latest = library.latestSnapshots[game.id.uuidString] {
                        ResumeLink(snapshot: latest, title: game.title)
                    } else {
                        Label("Ready to play", systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                    }
                }
                .font(.caption)
                .lineLimit(1)
            }
        }
        .padding(8)
        .background(background, in: RoundedRectangle(cornerRadius: 10))
        .contentShape(Rectangle())
        .dropDestination(for: URL.self) { urls, _ in
            library.attach(urls, to: game)
        } isTargeted: { targeted = $0 }
        .help(game.mediaFile == nil ? "\(game.title): drop its tape or disc image here" : "\(game.title): drop a picture here for its cover")
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(game.title), my game. \(game.mediaFile == nil ? "No tape or disc yet." : "Ready to play.")")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityActions {
            if let latest = library.latestSnapshots[game.id.uuidString] {
                Button("Resume") {
                    Player.restore(latest, title: game.title) { openWindow(id: MachineWindow.windowID) }
                }
            }
        }
    }

    private var background: AnyShapeStyle {
        if targeted { return AnyShapeStyle(Color.accentColor.opacity(0.3)) }
        return selected ? AnyShapeStyle(.selection.opacity(0.35)) : AnyShapeStyle(.clear)
    }
}

/// A game's own cover, or its title on a plain cover until it has one.
struct PersonalCover: View {
    let game: PersonalGame
    @State private var image: NSImage?

    var body: some View {
        Group {
            if let image {
                Image(nsImage: image)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .coverPop()
                    .clipShape(RoundedRectangle(cornerRadius: 3))
            } else {
                ZStack {
                    RoundedRectangle(cornerRadius: 3)
                        .fill(LinearGradient(colors: [Color(red: 0.24, green: 0.1, blue: 0.1), Color(red: 0.1, green: 0.05, blue: 0.05)],
                                             startPoint: .top, endPoint: .bottom))
                    VStack(spacing: 8) {
                        Text(game.title.uppercased())
                            .font(.system(.title3, design: .monospaced).weight(.bold))
                            .multilineTextAlignment(.center)
                            .foregroundStyle(Color(red: 0.95, green: 0.89, blue: 0.75))
                        Text("Drop a cover here")
                            .font(.caption2)
                            .foregroundStyle(.white.opacity(0.6))
                    }
                    .padding(10)
                }
                .aspectRatio(0.7, contentMode: .fit)
            }
        }
        .accessibilityHidden(true)
        .task(id: game.coverFile) {
            guard let url = GameLibrary.shared.myGames.coverURL(game) else {
                image = nil
                return
            }
            image = await Task.detached { NSImage(contentsOf: url) }.value
        }
    }
}

/// The empty book at the end of My Games: drop tapes, discs and pictures
/// on it, or click it to choose them.
struct AddGameTile: View {
    @State private var library = GameLibrary.shared
    @State private var targeted = false

    var body: some View {
        VStack(spacing: 8) {
            ZStack {
                RoundedRectangle(cornerRadius: 6)
                    .strokeBorder(style: StrokeStyle(lineWidth: 2, dash: [6]))
                    .foregroundStyle(targeted ? Color.accentColor : .secondary.opacity(0.6))
                VStack(spacing: 8) {
                    Image(systemName: "plus")
                        .font(.largeTitle)
                    Text("Drop tapes, disc images or cover pictures here")
                        .font(.caption)
                        .multilineTextAlignment(.center)
                }
                .foregroundStyle(.secondary)
                .padding(12)
            }
            .aspectRatio(0.7, contentMode: .fit)
            .frame(height: 210)
            Text("Add a Game")
                .font(.headline)
            Text(" ").font(.caption)
        }
        .padding(8)
        .contentShape(Rectangle())
        .onTapGesture { library.chooseFiles() }
        .dropDestination(for: URL.self) { urls, _ in
            let wanted = urls.filter { MyGames.isMediaName($0) || MyGames.isCoverName($0) }
            library.addFiles(wanted)
            return !wanted.isEmpty
        } isTargeted: { targeted = $0 }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Add a game: choose tapes, disc images and cover pictures")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { library.chooseFiles() }
    }
}

/// One of My Games in the details panel.
struct PersonalGameDetail: View {
    let game: PersonalGame
    let openMachine: () -> Void
    @State private var library = GameLibrary.shared
    @State private var snapshots: [SnapshotManifest] = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                PersonalCover(game: game)
                    .frame(maxHeight: 260)
                    .frame(maxWidth: .infinity)
                    .shadow(color: .black.opacity(0.3), radius: 6, y: 3)
                    .dropDestination(for: URL.self) { urls, _ in _ = library.attach(urls, to: game) }
                VStack(alignment: .leading, spacing: 4) {
                    Text(game.title)
                        .font(.title2.weight(.semibold))
                    let byline = [game.publisher, game.year.map(String.init)].compactMap { $0 }.joined(separator: ", ")
                    if !byline.isEmpty {
                        Text(byline).foregroundStyle(.secondary)
                    }
                    Text("My game").font(.callout).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)

                if game.mediaFile != nil {
                    Button {
                        Player.play(game, openMachine: openMachine)
                    } label: {
                        Label("Play", systemImage: "play.fill").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                    .keyboardShortcut(.defaultAction)
                    if let latest = snapshots.first {
                        ResumeButton(snapshot: latest, title: game.title, openMachine: openMachine)
                    }
                } else {
                    Text("Add the game’s tape or disc image to play it: drop it on the game, or choose it.")
                        .font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                    Button {
                        library.chooseMedia(for: game)
                    } label: {
                        Text("Choose Tape or Disc…").frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                }
                HStack {
                    Button("Edit…") { library.edit(game) }
                    if game.mediaFile != nil {
                        Button(game.mediaKind == .disc ? "Replace Disc…" : "Replace Tape…") { library.chooseMedia(for: game) }
                    }
                    Button(game.coverFile == nil ? "Add Cover…" : "Change Cover…") { library.chooseCover(for: game) }
                }
                .buttonStyle(.link)
                HStack {
                    if let url = library.myGames.mediaURL(game) {
                        Button("Show in Finder") { Platform.reveal(url) }
                    }
                    Button("Remove…") { library.remove(game) }
                }
                .buttonStyle(.link)

                Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 6) {
                    GridRow {
                        Text("Plays on").foregroundStyle(.secondary)
                        Text(game.machineSummary)
                    }
                    GridRow {
                        Text("Starts by").foregroundStyle(.secondary)
                        switch game.start {
                        case .load:
                            if game.mediaKind == .disc {
                                Text("Booting the disc")
                            } else {
                                Text("CHAIN \"\"").font(.system(.callout, design: .monospaced))
                            }
                        case .insertOnly: Text(game.mediaKind == .disc ? "Putting the disc in" : "Putting the tape in")
                        case .type(let command):
                            Text(command.isEmpty ? "Putting it in" : command)
                                .font(.system(.callout, design: .monospaced))
                        }
                    }
                }
                .font(.callout)

                if let notes = game.notes {
                    Text(notes)
                        .fixedSize(horizontal: false, vertical: true)
                }

                if game.mediaFile != nil || !snapshots.isEmpty {
                    SnapshotList(snapshots: snapshots, ownerTitle: game.title)
                }
            }
            .padding(16)
        }
        .task(id: "\(game.id)-\(library.snapshotChanges)") {
            snapshots = await library.snapshots.history(owner: game.id.uuidString)
        }
    }
}
