import Foundation

/// What MacElk shows when it opens: the welcome screen, or straight into an
/// Electron or the Game Library. Chosen on the welcome screen and in
/// Settings.
enum LaunchScreen: String, CaseIterable, Identifiable {
    case welcome
    case machine
    case games

    var id: String { rawValue }

    static let defaultsKey = "MacElkLaunchScreen"

    var title: String {
        switch self {
        case .welcome: "The Welcome Screen"
        case .machine: "An Acorn Electron"
        case .games: "The Game Library"
        }
    }

    static var preference: LaunchScreen {
        get { UserDefaults.standard.string(forKey: defaultsKey).flatMap(LaunchScreen.init(rawValue:)) ?? .welcome }
        set { UserDefaults.standard.set(newValue.rawValue, forKey: defaultsKey) }
    }

    /// What this launch shows: the setting as it was when the app started.
    /// Window captures need an Electron.
    nonisolated static let atLaunch: LaunchScreen = isCaptureRun ? .machine : preference

    /// A documentation capture run, driven from outside.
    nonisolated static let isCaptureRun = UserDefaults.standard.string(forKey: "MacElkCaptureDirectory") != nil
}
