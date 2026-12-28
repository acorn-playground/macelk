import CElk

/// A disc: both sides' surfaces, which the drive reads and writes pulse by
/// pulse. (core/src/discs)
///
/// While it's in a machine's drive it's the machine's, and this is a way to
/// look at it; out of one, it's this.
public final class Disc {
    public enum Error: Swift.Error, Equatable {
        case tooLarge
        case badSize
        /// The disc holds sectors an SSD/DSD can't (e.g. copy protection).
        case notDFSImage(shortfalls: [String])

        init(status: Int32, shortfalls: String) {
            switch status {
            case 1: self = .tooLarge
            case 2: self = .badSize
            default: self = .notDFSImage(shortfalls: shortfalls.split(separator: "\n").map(String.init))
            }
        }
    }

    enum Place {
        /// Out of a drive (nil: it's gone, as a rewind to before it went in
        /// leaves it).
        case own(OpaquePointer?)
        case drive(Electron, Int)
    }

    private var owned: OpaquePointer?
    private unowned(unsafe) var machine: Electron?
    private var drive = 0

    /// (The machine lets go of its discs before it goes itself.)
    var place: Place {
        get { machine.map { .drive($0, drive) } ?? .own(owned) }
        set {
            switch newValue {
            case .own(let disc): (owned, machine) = (disc, nil)
            case .drive(let machine, let drive): (owned, self.machine, self.drive) = (nil, machine, drive)
            }
        }
    }

    init(_ disc: OpaquePointer) {
        owned = disc
    }

    init(in machine: Electron, drive: Int) {
        self.machine = machine
        self.drive = drive
    }

    deinit {
        if let owned { elk_disc_free(owned) }
    }

    var core: OpaquePointer? { machine.map { elk_machine_disc($0.core, Int32(drive)) } ?? owned }

    /// Lets go of the disc, for `taker` to have. (Another machine keeps a
    /// copy, as if both had it.)
    func give(to taker: Electron) -> OpaquePointer? {
        guard let machine else {
            defer { owned = nil }
            return owned
        }
        let copy = core.map(elk_disc_clone)
        let drive = drive
        machine.forgetDisc(in: drive)
        if machine === taker { machine.insertDisc(nil, drive: drive) }
        return copy
    }

    /// Called when the machine has written to the disc, after it's run.
    public var onWritten: (() -> Void)?

    func tellWritten() {
        if let core, elk_disc_take_written(core) { onWritten?() }
    }

    // MARK: Images

    /// Disc image file formats.
    public enum ImageFormat: String, Sendable, CaseIterable {
        /// DFS, one side.
        case ssd
        /// DFS, both sides interleaved by track.
        case dsd
        /// ADFS S or M (one side; also .ads, .adm).
        case adf
        /// ADFS L (both sides).
        case adl
        /// The Master 512's 800K DOS format: 80 tracks a side, five 1024-byte
        /// sectors (1-5), both sides interleaved by track, as BeebEm has it.
        case img
        /// 720K PC DOS: 80 tracks a side, nine 512-byte sectors (1-9), both
        /// sides interleaved by track.
        case dos

        /// As the core numbers them.
        var number: Int32 { Int32(Self.allCases.firstIndex(of: self)!) }

        init?(number: Int32) {
            guard Self.allCases.indices.contains(Int(number)) else { return nil }
            self = Self.allCases[Int(number)]
        }

        /// The format a file name's extension says.
        public init?(path: String) {
            self.init(number: ElkCore.give(path) { elk_disc_format($0, $1) })
        }

        /// The file name extensions of all of them.
        public static let extensions = ["ssd", "dsd", "adf", "ads", "adm", "adl", "img", "dos"]
    }

    public static func fromImage(_ bytes: [UInt8], format: ImageFormat) throws -> Disc {
        var status: Int32 = 0
        let (disc, shortfalls) = withError { elk_disc_from_image(bytes, bytes.count, format.number, &status, $0) }
        guard let disc else { throw Error(status: status, shortfalls: shortfalls) }
        return Disc(disc)
    }

    /// A disc from an image file, by its name's extension (an .ssd, if it
    /// says nothing).
    public static func fromImage(_ bytes: [UInt8], named path: String) throws -> Disc {
        try fromImage(bytes, format: ImageFormat(path: path) ?? .ssd)
    }

    /// The disc as an image file. Throws if the format can't hold it.
    public func toImage(_ format: ImageFormat) throws -> [UInt8] {
        guard let core else { throw Error.badSize }
        var status: Int32 = 0
        let (image, shortfalls) = withError { elk_disc_image(core, format.number, &status, $0) }
        guard let image = take(image) else { throw Error(status: status, shortfalls: shortfalls) }
        return image
    }
}

/// One of a machine's disc drives.
public struct DiscDrive {
    let machine: Electron
    public let id: Int

    public var disc: Disc? { machine.disc(in: id) }

    /// Puts a disc in (nil takes it out).
    public func insert(_ disc: Disc?) {
        machine.insertDisc(disc, drive: id)
    }
}

/// A machine's 1770 disc controller.
public struct WD1770 {
    public let drives: [DiscDrive]
}
