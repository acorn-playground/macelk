import ElkCore
import Foundation

/// The bundled ROM images (see ROMs/README.md for where each came from).
public enum ElkROMs {
    public enum Image: String, CaseIterable, Sendable {
        /// Electron OS 1.00.
        case os100 = "os100"
        /// BBC BASIC 2, in pages 10 and 11.
        case basic2 = "basic2"
        /// The Plus 1's Expansion 1.00 (4K, mirrored to 8K), in page 12.
        case plus1 = "plus1-100"
        /// The Plus 3's Acorn ADFS 1.00, in page 4.
        case adfs100 = "adfs100"
        /// ACP's 1770 DFS 2.20 for the Plus 3.
        case acpDFS220 = "acp-dfs220"
        /// Slogger's Master RAM Board OS 3.00 (replaces OS 1.00).
        case mrbOS300 = "mrb-os300"
        /// The CSS Sound Expansion's ROM 3.0.
        case cssSoundExpansion = "css-sound-expansion-300"
        /// The 6502 Second Processor's Tube OS 1.10 (2K).
        case tube110 = "tube110"
    }

    /// The resource bundle. In an app it's in Contents/Resources (SwiftPM's
    /// Bundle.module only looks next to the executable, which codesign
    /// won't accept); elsewhere, Bundle.module finds it.
    static let bundle: Bundle = {
        let name = "macelk_ElkROMs.bundle"
        if let url = Bundle.main.resourceURL?.appendingPathComponent(name),
           let bundle = Bundle(url: url) {
            return bundle
        }
        return Bundle.module
    }()

    public static func data(_ image: Image) -> [UInt8] {
        guard let url = bundle.url(forResource: image.rawValue, withExtension: "rom", subdirectory: "ROMs"),
              let data = try? Data(contentsOf: url) else {
            preconditionFailure("missing bundled ROM \(image.rawValue)")
        }
        return [UInt8](data)
    }

    /// The Plus 3's 3½-inch drives' noises (MAME's recordings, CC0).
    public static func discDriveSounds() -> DiscDriveSounds? {
        let names: [DiscDriveSounds.Sound: String] = [
            .spinStartLoaded: "spin_start_loaded", .spinStartEmpty: "spin_start_empty",
            .spinLoaded: "spin_loaded", .spinEmpty: "spin_empty", .spinEnd: "spin_end",
            .step: "step_1_1", .seek2ms: "seek_2ms", .seek6ms: "seek_6ms", .seek12ms: "seek_12ms", .seek20ms: "seek_20ms",
        ]
        var rate = 0.0
        var samples: [[Float]] = []
        for sound in DiscDriveSounds.Sound.allCases {
            guard let url = bundle.url(forResource: "35_\(names[sound]!)", withExtension: "wav", subdirectory: "Sounds"),
                  let data = try? Data(contentsOf: url),
                  let wav = DiscDriveSounds.decodeWAV([UInt8](data)),
                  rate == 0 || wav.rate == rate else { return nil }
            rate = wav.rate
            samples.append(wav.samples)
        }
        return DiscDriveSounds(rate: rate, samples: samples)
    }

    /// Everything the machine and its expansions might want, keyed for
    /// `Electron.Configuration`.
    public static var all: Electron.ROMSet {
        Electron.ROMSet(
            os: data(.os100),
            basic: data(.basic2),
            plus1: data(.plus1),
            adfs: data(.adfs100),
            dfs: data(.acpDFS220),
            mrbOS: data(.mrbOS300),
            soundExpansion: data(.cssSoundExpansion),
            tubeClient: data(.tube110)
        )
    }
}
