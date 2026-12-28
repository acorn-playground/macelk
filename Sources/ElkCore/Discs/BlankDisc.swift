import CElk

/// Blank, formatted disc images, as DFS's *FORM and ADFS's FORM utility
/// leave them: an empty catalogue (DFS) or free space map and root directory
/// (ADFS), ready to save to.
public enum BlankDisc: String, Sendable, CaseIterable, Identifiable {
    case dfs40
    case dfs80
    case dfsDoubleSided40
    case dfsDoubleSided80
    /// ADFS S: 40 tracks, one side.
    case adfsS
    /// ADFS M: 80 tracks, one side.
    case adfsM
    /// ADFS L: 80 tracks, both sides.
    case adfsL

    public var id: Self { self }

    /// As the core numbers them.
    private var number: Int32 { Int32(Self.allCases.firstIndex(of: self)!) }

    public var name: String {
        switch self {
        case .dfs40: "DFS, 40 tracks, single-sided (100K)"
        case .dfs80: "DFS, 80 tracks, single-sided (200K)"
        case .dfsDoubleSided40: "DFS, 40 tracks, double-sided (200K)"
        case .dfsDoubleSided80: "DFS, 80 tracks, double-sided (400K)"
        case .adfsS: "ADFS S, 40 tracks (160K)"
        case .adfsM: "ADFS M, 80 tracks (320K)"
        case .adfsL: "ADFS L, 80 tracks, double-sided (640K)"
        }
    }

    public var isADFS: Bool { elk_blank_is_adfs(number) }

    public var format: Disc.ImageFormat { Disc.ImageFormat(number: elk_blank_format(number))! }

    /// The longest title the format holds: DFS's 12 characters, or an ADFS
    /// directory title's 19.
    public var maxTitleLength: Int { Int(elk_blank_max_title_length(number)) }

    /// The image, with a title.
    public func image(title: String = "") -> [UInt8] {
        take(give(title) { elk_blank_image(number, $0, $1) }) ?? []
    }
}
