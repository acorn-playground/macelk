import AppKit
import ElkCore
import UniformTypeIdentifiers

/// AppKit's panels, alerts and clipboard, as the app uses them. Panels run
/// modally, so completions are called before these return.
@MainActor
enum Platform {
    enum FileKind {
        case discs, tapes, saveState, png, movie, rom, pdf, any
        /// Discs, tapes and save states: what an Electron can open.
        case media
        /// Pictures (covers).
        case images
        /// Tapes and discs (a game's).
        case tapesAndDiscs
        /// Tapes, discs and pictures (games and their covers).
        case tapesDiscsAndImages
    }

    static let stateType = UTType(exportedAs: "com.accidentalfish.macelk.state", conformingTo: .data)
    static let discTypes: [UTType] = ["ssd", "dsd", "adf", "adl", "adm", "img", "hfe"].compactMap {
        UTType(filenameExtension: $0, conformingTo: .data)
    }
    static let tapeTypes: [UTType] = ["uef", "csw"].compactMap { UTType(filenameExtension: $0, conformingTo: .data) }
    static let romTypes: [UTType] = ["rom", "bin"].compactMap { UTType(filenameExtension: $0, conformingTo: .data) }

    static func contentTypes(_ kind: FileKind) -> [UTType] {
        switch kind {
        case .discs: discTypes
        case .tapes: tapeTypes
        case .saveState: [UTType(filenameExtension: SaveStateFile.fileExtension, conformingTo: .data) ?? stateType]
        case .png: [.png]
        case .movie: [.mpeg4Movie, .quickTimeMovie]
        case .rom: romTypes
        case .pdf: [.pdf]
        case .any: []
        case .media: discTypes + tapeTypes + contentTypes(.saveState)
        case .images: [.image]
        case .tapesAndDiscs: tapeTypes + discTypes
        case .tapesDiscsAndImages: tapeTypes + discTypes + [.image]
        }
    }

    static func chooseFiles(_ kind: FileKind, multiple: Bool = false, message: String? = nil,
                            completion: @MainActor ([URL]) -> Void) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = contentTypes(kind)
        panel.allowsMultipleSelection = multiple
        panel.allowsOtherFileTypes = true
        if let message {
            panel.message = message
        }
        guard panel.runModal() == .OK else {
            completion([])
            return
        }
        completion(panel.urls)
    }

    static func chooseSaveLocation(_ kind: FileKind, suggestedName: String, message: String?,
                                   completion: @MainActor (URL?) -> Void) {
        chooseSaveLocation(kind, suggestedName: suggestedName, completion: completion)
    }

    static func chooseSaveLocation(_ kind: FileKind, suggestedName: String, completion: @MainActor (URL?) -> Void) {
        let panel = NSSavePanel()
        panel.allowedContentTypes = contentTypes(kind)
        panel.nameFieldStringValue = suggestedName
        guard panel.runModal() == .OK, let url = panel.url else {
            completion(nil)
            return
        }
        completion(url)
    }

    static func noteRecentDocument(_ url: URL) {
        NSDocumentController.shared.noteNewRecentDocumentURL(url)
    }

    static func showError(_ error: Error) {
        NSAlert(error: error).runModal()
    }

    static func showAlert(title: String, message: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.runModal()
    }

    /// Asks before doing something; true if the user said to go ahead.
    static func confirm(title: String, message: String, action: String, destructive: Bool = false) -> Bool {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.addButton(withTitle: action)
        alert.addButton(withTitle: "Cancel")
        alert.buttons.first?.hasDestructiveAction = destructive
        return alert.runModal() == .alertFirstButtonReturn
    }

    static func reveal(_ url: URL) {
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    static func readClipboardText(_ completion: @MainActor (String) -> Void) {
        guard let text = NSPasteboard.general.string(forType: .string) else { return }
        completion(text)
    }

    static func copyToClipboard(png: Data) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setData(png, forType: .png)
    }

    /// A timestamp for file names: "2026-12-03 at 14.05.09".
    static var timestamp: String {
        let formatter = DateFormatter()
        formatter.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        return formatter.string(from: Date())
    }
}
