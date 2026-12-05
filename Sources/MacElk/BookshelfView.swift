import AppKit
import ElkLibrary
import SwiftUI

/// The shelves of the game library, one to a tab.
enum ShelfTab: String, CaseIterable, Identifiable {
    /// The Electron Top 20, from The Lairds Lair's vote.
    case top20
    /// The user's own.
    case myGames

    var id: Self { self }

    var name: String {
        switch self {
        case .top20: "Electron Top 20"
        case .myGames: "My Games"
        }
    }
}

/// The game library: the Electron Top 20 (as voted for by the retro
/// community, for The Lairds Lair), with their covers and tapes, ready to
/// play; and My Games, the user's own. (After MacBeeb's bookshelf, without
/// its downloads: MacElk comes with its games.)
struct BookshelfView: View {
    static let windowID = "bookshelf"
    static let title = "Game Library"

    @State private var library = GameLibrary.shared
    @AppStorage("MacElkLibraryTab") private var tab = ShelfTab.top20
    @State private var selection: String?
    @State private var showingDetail = false
    @State private var columns = 4
    @FocusState private var gridFocused: Bool
    @Environment(\.openWindow) private var openWindow
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let tileWidth: CGFloat = 168
    private static let detailWidth: CGFloat = 320
    private static let spacing: CGFloat = 28
    /// The column count kept while the details panel slides in or out, so
    /// the tiles move to their new rows once, after it, not on every frame.
    @State private var heldColumns: Int?
    @State private var release: Task<Void, Never>?
    @State private var gridWidth: CGFloat = 0
    private var grid: ShelfLayout {
        ShelfLayout(tileWidth: Self.tileWidth, spacing: Self.spacing, heldColumns: heldColumns)
    }
    /// My Games' selection IDs.
    private static func myID(_ game: PersonalGame) -> String { "my-\(game.id.uuidString)" }

    var body: some View {
        ScrollViewReader { scroller in
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    Group {
                        switch tab {
                        case .top20: header
                        case .myGames: myGamesHeader
                        }
                    }
                    Group {
                        switch tab {
                        case .top20: shelfGrid
                        case .myGames: myGamesGrid
                        }
                    }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
                        gridWidth = width
                        columns = ShelfLayout.columns(in: width, tileWidth: Self.tileWidth, spacing: Self.spacing)
                    }
                    // Tiles slide to their new rows when the column count changes.
                    .animation(reduceMotion ? nil : .smooth(duration: 0.3), value: columns)
                    .focusable()
                    .focusEffectDisabled()
                    .focused($gridFocused)
                    .onMoveCommand { direction in
                        move(direction)
                        if let selection { withAnimation(reduceMotion ? nil : .default) { scroller.scrollTo(selection) } }
                    }
                    .onKeyPress(.return) {
                        guard let selection else { return .ignored }
                        primaryAction(for: selection)
                        return .handled
                    }
                    .onKeyPress(.escape) {
                        guard showingDetail else { return .ignored }
                        showingDetail = false
                        return .handled
                    }
                    if tab == .top20 {
                        credit
                    }
                }
                .padding(24)
            }
        }
        .background(.background)
        .inspector(isPresented: $showingDetail) {
            Group {
                if let selection, let game = library.catalogue.games.first(where: { $0.id == selection }) {
                    GameDetail(game: game, openMachine: openMachine)
                } else if let game = selectedPersonalGame {
                    PersonalGameDetail(game: game, openMachine: openMachine)
                }
            }
            // A fixed width, so the grid knows where it'll end up.
            .inspectorColumnWidth(Self.detailWidth)
        }
        // Tapes, discs and pictures become My Games.
        .dropDestination(for: URL.self) { urls, _ in
            let wanted = urls.filter { MyGames.isMediaName($0) || MyGames.isCoverName($0) }
            library.addFiles(wanted)
            return !wanted.isEmpty
        }
        .sheet(item: Binding(get: { library.drafts.first },
                             set: { if $0 == nil, let draft = library.drafts.first { library.cancel(draft) } })) { draft in
            GameDetailsSheet(draft: draft)
        }
        .navigationTitle(Self.title)
        .navigationSubtitle(tab.name)
        // The panel's about to slide in or out: move the tiles straight to
        // the columns there'll be room for, alongside it, and keep them there
        // until it's done. Until then the panel covers any that don't fit yet.
        .onChange(of: showingDetail) { _, showing in
            let width = gridWidth + (showing ? -Self.detailWidth : Self.detailWidth)
            let target = ShelfLayout.columns(in: width, tileWidth: Self.tileWidth, spacing: Self.spacing)
            release?.cancel()
            withAnimation(reduceMotion ? nil : .smooth(duration: 0.3)) { heldColumns = target }
            release = Task {
                try? await Task.sleep(for: .milliseconds(500))
                guard !Task.isCancelled else { return }
                withAnimation(reduceMotion ? nil : .smooth(duration: 0.3)) { heldColumns = nil }
            }
        }
        .onChange(of: tab) {
            selection = nil
            showingDetail = false
            gridFocused = true
        }
        // A tape, disc or picture that's to be one of My Games: show them.
        .onChange(of: library.drafts.count) { old, new in
            if new > old { tab = .myGames }
        }
        .onChange(of: library.requestedSelection, initial: true) {
            guard let id = library.requestedSelection else { return }
            library.requestedSelection = nil
            if library.catalogue.game(id: id) != nil {
                tab = .top20
            } else if id == ShelfTab.myGames.rawValue {
                tab = .myGames
                return
            }
            Task {
                // After the tab change has cleared the selection.
                try? await Task.sleep(for: .milliseconds(50))
                select(id)
            }
        }
        .onAppear {
            gridFocused = true
        }
        .toolbar {
            ToolbarItem(placement: .principal) {
                Picker("Shelf", selection: $tab) {
                    ForEach(ShelfTab.allCases) { tab in
                        Text(tab.name).tag(tab)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .help("Choose a shelf")
            }
            ToolbarItem {
                Button {
                    openMachine()
                } label: {
                    Label("Electron", systemImage: "keyboard")
                }
                .help("Open an Electron window, to use without a game from the shelf")
            }
            ToolbarItem {
                Button {
                    library.chooseFiles()
                } label: {
                    Label("Add Games…", systemImage: "plus")
                }
                .help("Add your own games: tapes, disc images and cover pictures")
            }
            ToolbarItem {
                Button {
                    showingDetail.toggle()
                } label: {
                    Label("Details", systemImage: "sidebar.right")
                }
                .help("Show or hide the details of the selected game")
            }
        }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(library.catalogue.title)
                .font(.largeTitle.weight(.semibold))
            Text(library.catalogue.subtitle + ". Every one is here, tape and all, ready to play.")
                .font(.title3)
                .foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    private var shelfGrid: some View {
        grid {
            ForEach(library.catalogue.games) { game in
                ShelfTile(game: game, selected: selection == game.id)
                    .id(game.id)
                    .onTapGesture {
                        select(game.id)
                        gridFocused = true
                    }
                    .simultaneousGesture(TapGesture(count: 2).onEnded { playIfPossible(game) })
                    .accessibilityAction { select(game.id) }
            }
        }
    }

    private var myGamesHeader: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 4) {
                Text("My Games")
                    .font(.largeTitle.weight(.semibold))
                Text("Drag in tapes, disc images and cover pictures, in either order or together.")
                    .font(.title3)
                    .foregroundStyle(.secondary)
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
            Spacer()
            Button("Add Games…") { library.chooseFiles() }
        }
    }

    /// The user's own games, and a book to add more.
    private var myGamesGrid: some View {
        grid {
            ForEach(library.personalGames) { game in
                PersonalTile(game: game, selected: selection == Self.myID(game))
                    .id(Self.myID(game))
                    .onTapGesture {
                        select(Self.myID(game))
                        gridFocused = true
                    }
                    .simultaneousGesture(TapGesture(count: 2).onEnded {
                        if game.mediaFile != nil { Player.play(game, openMachine: openMachine) }
                    })
                    .accessibilityAction { select(Self.myID(game)) }
                    .contextMenu {
                        Button("Edit…") { library.edit(game) }
                        Button(game.mediaFile == nil ? "Choose Tape or Disc…" : "Replace Tape or Disc…") {
                            library.chooseMedia(for: game)
                        }
                        Button(game.coverFile == nil ? "Add Cover…" : "Change Cover…") { library.chooseCover(for: game) }
                        Divider()
                        Button("Remove…") { library.remove(game) }
                    }
            }
            AddGameTile()
        }
    }

    private var selectedPersonalGame: PersonalGame? {
        library.personalGames.first { Self.myID($0) == selection }
    }

    private var credit: some View {
        VStack(alignment: .leading, spacing: 6) {
            Divider()
            Text(library.catalogue.source.credit)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            Link("Watch The Lairds Lair’s countdown on YouTube ↗", destination: library.catalogue.source.url)
                .font(.callout)
        }
        .padding(.top, 8)
    }

    // MARK: Selection and keys

    private func select(_ id: String) {
        selection = id
        showingDetail = true
    }

    private func move(_ direction: MoveCommandDirection) {
        let ids = switch tab {
        case .top20: library.catalogue.games.map(\.id)
        case .myGames: library.personalGames.map(Self.myID)
        }
        guard !ids.isEmpty else { return }
        let current = selection.flatMap(ids.firstIndex(of:))
        let step = switch direction {
        case .left: -1
        case .right: 1
        case .up: -columns
        case .down: columns
        @unknown default: 0
        }
        let next = current.map { min(max($0 + step, 0), ids.count - 1) } ?? 0
        selection = ids[next]
    }

    /// Return on a tile: play it.
    private func primaryAction(for id: String) {
        showingDetail = true
        if let game = selectedPersonalGame, Self.myID(game) == id {
            if game.mediaFile != nil { Player.play(game, openMachine: openMachine) }
            return
        }
        if let game = library.catalogue.game(id: id) {
            playIfPossible(game)
        }
    }

    /// Plays a top 20 game, if its tape is here.
    private func playIfPossible(_ game: CuratedGame) {
        guard ElkLibrary.tapeURL(for: game) != nil else { return }
        Player.play(game, openMachine: openMachine)
    }

    private func openMachine() {
        openWindow(id: MachineWindow.windowID)
    }
}

/// The shelf's grid: as many columns of same-sized tiles as fit, from the
/// left, each row's tiles sitting on its bottom. Unlike a LazyVGrid, it
/// animates a change in the number of columns by moving each tile to its
/// new place, rather than rebuilding the rows.
private struct ShelfLayout: Layout {
    let tileWidth: CGFloat
    let spacing: CGFloat
    /// Columns to use whatever the width; the rest are hidden for the while.
    var heldColumns: Int?

    static func columns(in width: CGFloat, tileWidth: CGFloat, spacing: CGFloat) -> Int {
        guard width.isFinite, width > 0 else { return 1 }
        return max(1, Int((width + spacing) / (tileWidth + spacing)))
    }

    private func rows(_ width: CGFloat, _ subviews: Subviews) -> [(range: Range<Int>, height: CGFloat)] {
        let columns = heldColumns ?? Self.columns(in: width, tileWidth: tileWidth, spacing: spacing)
        let proposal = ProposedViewSize(width: tileWidth, height: nil)
        return stride(from: 0, to: subviews.count, by: columns).map { start in
            let range = start..<min(start + columns, subviews.count)
            return (range, range.map { subviews[$0].sizeThatFits(proposal).height }.max() ?? 0)
        }
    }

    private func height(of rows: [(range: Range<Int>, height: CGFloat)]) -> CGFloat {
        rows.reduce(0) { $0 + $1.height } + spacing * CGFloat(max(rows.count - 1, 0))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        // SwiftUI asks with nil, zero and infinite widths to find the
        // window's ideal, minimum and maximum sizes: one column, at least.
        switch proposal.width {
        case let width? where width.isFinite:
            let width = max(width, tileWidth)
            return CGSize(width: width, height: height(of: rows(width, subviews)))
        case nil:
            let width = (tileWidth + spacing) * 4 - spacing
            return CGSize(width: width, height: height(of: rows(width, subviews)))
        default:
            // As wide as it's given, in one row.
            let width = (tileWidth + spacing) * CGFloat(max(subviews.count, 1))
            return CGSize(width: .infinity, height: height(of: rows(width, subviews)))
        }
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let proposal = ProposedViewSize(width: tileWidth, height: nil)
        var y = bounds.minY
        for row in rows(bounds.width, subviews) {
            for (column, index) in row.range.enumerated() {
                let x = bounds.minX + CGFloat(column) * (tileWidth + spacing)
                subviews[index].place(at: CGPoint(x: x, y: y + row.height), anchor: .bottomLeading, proposal: proposal)
            }
            y += row.height + spacing
        }
    }
}

/// One game on the shelf: its cover, rank and title, and whether it's
/// ready to play.
private struct ShelfTile: View {
    let game: CuratedGame
    let selected: Bool
    @State private var library = GameLibrary.shared
    @Environment(\.openWindow) private var openWindow

    static let coverHeight: CGFloat = 210

    private var playable: Bool { ElkLibrary.tapeURL(for: game) != nil }

    var body: some View {
        VStack(spacing: 8) {
            // Nothing drawn over the artwork: the rank and state go below.
            CoverImage(game: game)
                .saturation(playable ? 1 : 0.4)
                .opacity(playable ? 1 : 0.7)
                .shadow(color: .black.opacity(0.35), radius: 6, y: 4)
                .frame(height: Self.coverHeight, alignment: .bottom)
                .frame(maxWidth: .infinity)
            VStack(spacing: 3) {
                HStack(spacing: 6) {
                    Text("\(game.rank)")
                        .font(.headline.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Text(game.title)
                        .font(.headline)
                }
                .lineLimit(1)
                status
                    .font(.caption)
                    .lineLimit(1)
            }
        }
        .padding(8)
        .background(selected ? AnyShapeStyle(.selection.opacity(0.35)) : AnyShapeStyle(.clear),
                    in: RoundedRectangle(cornerRadius: 10))
        .contentShape(Rectangle())
        .help("#\(game.rank) \(game.title) — \(statusText)")
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Number \(game.rank), \(game.title). \(statusText).")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityActions {
            if playable {
                Button("Play") { Player.play(game) { openWindow(id: MachineWindow.windowID) } }
            }
            if let latest = library.latestSnapshots[game.id] {
                Button("Resume") {
                    Player.restore(latest, title: game.title) { openWindow(id: MachineWindow.windowID) }
                }
            }
        }
    }

    @ViewBuilder private var status: some View {
        if !playable {
            Label("Tape not included", systemImage: "recordingtape")
                .foregroundStyle(.secondary)
        } else if let latest = library.latestSnapshots[game.id] {
            ResumeLink(snapshot: latest, title: game.title)
        } else {
            Label("Ready to play", systemImage: "checkmark.circle.fill")
                .foregroundStyle(.green)
        }
    }

    private var statusText: String {
        if !playable { return "Tape not included" }
        return library.latestSnapshots[game.id] == nil ? "Ready to play" : "Ready to resume"
    }
}

/// A game's bundled cover at its own proportions, or a typographic stand-in.
struct CoverImage: View {
    let game: CuratedGame

    var body: some View {
        if let image = CoverCache.image(for: game) {
            Image(nsImage: image)
                .resizable()
                .interpolation(.high)
                .aspectRatio(contentMode: .fit)
                .coverPop()
                .clipShape(RoundedRectangle(cornerRadius: 3))
                .accessibilityHidden(true)
        } else {
            ZStack {
                RoundedRectangle(cornerRadius: 3)
                    .fill(LinearGradient(colors: [Color(white: 0.18), Color(white: 0.08)], startPoint: .top, endPoint: .bottom))
                VStack(spacing: 8) {
                    Text(game.title.uppercased())
                        .font(.system(.title3, design: .monospaced).weight(.bold))
                        .multilineTextAlignment(.center)
                        .foregroundStyle(.yellow)
                    if let publisher = game.publisher {
                        Text(publisher)
                            .font(.caption)
                            .foregroundStyle(.white.opacity(0.7))
                    }
                }
                .padding(10)
            }
            .aspectRatio(0.7, contentMode: .fit)
            .accessibilityHidden(true)
        }
    }
}

extension View {
    /// Old box scans are faded and flat: a little more colour and contrast
    /// makes them stand out on the shelf.
    func coverPop() -> some View {
        saturation(1.2).contrast(1.1)
    }
}

@MainActor
enum CoverCache {
    private static var images: [String: NSImage] = [:]

    static func image(for game: CuratedGame) -> NSImage? {
        if let image = images[game.id] { return image }
        guard let url = ElkLibrary.coverURL(for: game), let image = NSImage(contentsOf: url) else { return nil }
        images[game.id] = image
        return image
    }
}

// MARK: Details

private struct GameDetail: View {
    let game: CuratedGame
    let openMachine: () -> Void
    @State private var library = GameLibrary.shared
    @State private var snapshots: [SnapshotManifest] = []

    private var playable: Bool { ElkLibrary.tapeURL(for: game) != nil }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                CoverImage(game: game)
                    .frame(maxHeight: 260)
                    .frame(maxWidth: .infinity)
                    .shadow(color: .black.opacity(0.3), radius: 6, y: 3)
                VStack(alignment: .leading, spacing: 4) {
                    Text(game.title)
                        .font(.title2.weight(.semibold))
                    Text("#\(game.rank) in the Electron Top 20")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)

                actions

                Text(game.description)
                    .fixedSize(horizontal: false, vertical: true)

                if let tip = game.tip, playable {
                    Label {
                        Text(tip).fixedSize(horizontal: false, vertical: true)
                    } icon: {
                        Image(systemName: "lightbulb")
                    }
                    .font(.callout)
                    .foregroundStyle(.secondary)
                }

                Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 6) {
                    if let publisher = game.publisher {
                        GridRow {
                            Text("Publisher").foregroundStyle(.secondary)
                            Text(publisher + (game.year.map { ", \($0)" } ?? ""))
                        }
                    }
                    if let authors = game.authors {
                        GridRow {
                            Text("By").foregroundStyle(.secondary)
                            Text(authors)
                        }
                    }
                    GridRow {
                        Text("Plays on").foregroundStyle(.secondary)
                        Text(game.machine.summary)
                    }
                    if let optional = game.machine.optional {
                        GridRow {
                            Text("Optional").foregroundStyle(.secondary)
                            Text(optional).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    GridRow {
                        Text("Loads with").foregroundStyle(.secondary)
                        Text(game.loadCommand)
                            .font(.system(.callout, design: .monospaced))
                    }
                }
                .font(.callout)

                if playable || !snapshots.isEmpty {
                    SnapshotList(snapshots: snapshots, ownerTitle: game.title)
                }
            }
            .padding(16)
        }
        .task(id: "\(game.id)-\(library.snapshotChanges)") {
            snapshots = await library.snapshots.history(owner: game.id)
        }
    }

    @ViewBuilder private var actions: some View {
        VStack(alignment: .leading, spacing: 8) {
            if playable {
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
                Label("Tape not included", systemImage: "recordingtape")
                    .font(.headline)
                Text("This copy of MacElk doesn’t have \(game.title)’s tape (\(game.tapeFile)), so it can’t be played from the shelf.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

/// A game's quick saves, newest first: their screenshots, each a button
/// that carries on from there.
struct SnapshotList: View {
    let snapshots: [SnapshotManifest]
    let ownerTitle: String
    @State private var library = GameLibrary.shared
    @Environment(\.openWindow) private var openWindow

    private static let columns = [GridItem(.flexible(), spacing: 10, alignment: .top),
                                  GridItem(.flexible(), spacing: 10, alignment: .top)]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Snapshots").font(.headline)
                Spacer()
                if !snapshots.isEmpty {
                    Button("Delete All…") { deleteAll() }
                        .buttonStyle(.link)
                        .font(.callout)
                }
            }
            if snapshots.isEmpty {
                Text("While it’s playing, File ▸ Quick Save (⇧⌘F6) saves the game exactly as it is, and Quick Load (⇧⌘F5) goes back to it. The last five are kept. (On some keyboards, hold fn for F5 and F6.)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                Text("Click one to carry on from there.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            LazyVGrid(columns: Self.columns, alignment: .leading, spacing: 12) {
                ForEach(snapshots) { snapshot in
                    SnapshotCard(snapshot: snapshot) {
                        Player.restore(snapshot, title: ownerTitle) { openWindow(id: MachineWindow.windowID) }
                    }
                    .contextMenu {
                        Button("Resume from Here") {
                            Player.restore(snapshot, title: ownerTitle) { openWindow(id: MachineWindow.windowID) }
                        }
                        Divider()
                        Button("Delete Snapshot") { delete(snapshot) }
                    }
                }
            }
        }
    }

    private func delete(_ snapshot: SnapshotManifest) {
        Task {
            try? await library.snapshots.delete(snapshot)
            changed(snapshot.owner)
        }
    }

    private func deleteAll() {
        guard let owner = snapshots.first?.owner,
              Platform.confirm(title: "Delete all of \(ownerTitle)’s snapshots?", message: "This can’t be undone.",
                               action: "Delete", destructive: true) else { return }
        Task {
            try? await library.snapshots.deleteAll(owner: owner)
            changed(owner)
        }
    }

    private func changed(_ owner: String) {
        library.noteSnapshotsChanged()
        for machine in MachineController.all.values where machine.snapshotOwner?.id == owner {
            machine.refreshSnapshotHistory()
        }
    }
}

/// A snapshot as a button: its screenshot, and when it was saved.
struct SnapshotCard: View {
    let snapshot: SnapshotManifest
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 4) {
                SnapshotThumbnail(snapshot: snapshot)
                    .overlay {
                        RoundedRectangle(cornerRadius: 6)
                            .strokeBorder(hovering ? Color.accentColor : .secondary.opacity(0.3), lineWidth: hovering ? 2 : 1)
                    }
                    .overlay {
                        Image(systemName: "play.circle.fill")
                            .font(.largeTitle)
                            .symbolRenderingMode(.palette)
                            .foregroundStyle(.white, .black.opacity(0.55))
                            .opacity(hovering ? 1 : 0)
                    }
                Text(snapshot.created, format: Self.dateFormat)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help("Carry on from here")
        .accessibilityLabel("Snapshot from \(snapshot.created.formatted(date: .abbreviated, time: .shortened))")
        .accessibilityHint("Carries on from here")
    }

    /// "Thu 22 Oct, 14:32".
    static let dateFormat = Date.FormatStyle.dateTime.weekday(.abbreviated).day().month(.abbreviated).hour().minute()
}

/// A snapshot's screenshot, at the Electron's screen proportions.
struct SnapshotThumbnail: View {
    let snapshot: SnapshotManifest
    @State private var image: NSImage?

    var body: some View {
        Rectangle()
            .fill(.black)
            .aspectRatio(Renderer.aspect, contentMode: .fit)
            .overlay {
                if let image {
                    // Stretched to the box: the frame's pixels aren't square.
                    Image(nsImage: image).resizable().interpolation(.medium)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 6))
            .task(id: snapshot.id) {
                guard let url = await GameLibrary.shared.snapshots.thumbnailURL(snapshot) else { return }
                image = await Task.detached { NSImage(contentsOf: url) }.value
            }
    }
}

/// A tile's status when there's a snapshot: a link that carries on from
/// the newest.
struct ResumeLink: View {
    let snapshot: SnapshotManifest
    let title: String
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button {
            Player.restore(snapshot, title: title) { openWindow(id: MachineWindow.windowID) }
        } label: {
            Label("Resume", systemImage: "clock.arrow.circlepath")
        }
        .buttonStyle(.link)
        .help("Carry on from the snapshot saved \(snapshot.created.formatted(SnapshotCard.dateFormat))")
    }
}

/// The button under Play that carries on from the newest snapshot.
struct ResumeButton: View {
    let snapshot: SnapshotManifest
    let title: String
    let openMachine: () -> Void

    var body: some View {
        Button {
            Player.restore(snapshot, title: title, openMachine: openMachine)
        } label: {
            Label("Resume", systemImage: "clock.arrow.circlepath")
                .frame(maxWidth: .infinity)
        }
        .controlSize(.large)
        .help("Carry on from the snapshot saved \(snapshot.created.formatted(SnapshotCard.dateFormat))")
    }
}

/// Window ▸ Game Library.
struct BookshelfMenuItem: View {
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button("Game Library") { openWindow(id: BookshelfView.windowID) }
            .keyboardShortcut("k", modifiers: [.command, .shift])
    }
}
