import CElk
import Foundation

/// A disc's files, as its filing system keeps them: DFS (one side, or two,
/// which the BBC calls drives 0 and 2) or ADFS.
public struct DiscVolume: Sendable {
    /// (It never changes, so any thread can use it.)
    private final class Handle: @unchecked Sendable {
        let core: OpaquePointer
        init(_ core: OpaquePointer) { self.core = core }
        deinit { elk_volume_free(core) }
    }
    private let handle: Handle

    public enum ReadError: Error, Equatable, LocalizedError {
        /// Neither DFS nor ADFS (a DOS disc, or unformatted).
        case unrecognised
        /// Holds sectors a disc image can't, so changing it would lose them.
        case protected

        public var errorDescription: String? {
            switch self {
            case .unrecognised: "The disc isn’t formatted for DFS or ADFS."
            case .protected: "The disc has copy protection, which changing its files here would lose."
            }
        }
    }

    /// What the disc holds, read from its sectors.
    public init(disc: Disc) throws(ReadError) {
        var status: Int32 = 0
        guard let core = disc.core, let volume = elk_volume_new(core, &status) else {
            throw status == 2 ? .protected : .unrecognised
        }
        handle = Handle(volume)
    }

    /// Where files are: a DFS side (0, or 1 for the BBC's drive 2/3), or an
    /// ADFS directory (by sector; the root is 2).
    public struct Location: Sendable, Hashable {
        public var side: Int
        public var directory: Int

        public init(side: Int = 0, directory: Int = 2) {
            self.side = side
            self.directory = directory
        }
    }

    /// A file, or an ADFS directory.
    public struct Item: Sendable, Hashable, Identifiable {
        /// The name as *CAT shows it: DFS's with its directory unless that's
        /// "$" ("ELITE", "W.DATA").
        public var name: String
        /// DFS's "$.ELITE"; ADFS's name.
        public var fullName: String
        public var loadAddress: UInt32
        public var executionAddress: UInt32
        public var length: Int
        public var locked: Bool
        public var isDirectory: Bool
        /// ADFS's access letters ("WR", "DLR"); DFS's "L" if locked.
        public var access: String
        public var startSector: Int
        /// Its place among the items there.
        var index: Int

        public var id: String { fullName.uppercased() }
    }

    /// An `Item` as the core gives it.
    private struct FromCore: Decodable {
        var name: String
        var fullName: String
        var loadAddress: UInt32
        var executionAddress: UInt32
        var length: Int
        var locked: Bool
        var isDirectory: Bool
        var access: String
        var startSector: Int
    }

    public struct DirectoryError: Error, LocalizedError {
        public var errorDescription: String?
    }

    public var isADFS: Bool { elk_volume_is_adfs(handle.core) }

    public var sideCount: Int { Int(elk_volume_side_count(handle.core)) }

    public func items(at location: Location) throws(DirectoryError) -> [Item] {
        let (items, error) = withError {
            elk_volume_items(handle.core, Int32(location.side), Int64(location.directory), $0)
        }
        guard items.data != nil else { throw DirectoryError(errorDescription: error) }
        return take([FromCore].self, items).enumerated().map { index, item in
            Item(name: item.name, fullName: item.fullName, loadAddress: item.loadAddress,
                 executionAddress: item.executionAddress, length: item.length, locked: item.locked,
                 isDirectory: item.isDirectory, access: item.access, startSector: item.startSector, index: index)
        }
    }

    /// The contents of one of `items(at:)`.
    public func contents(of item: Item, at location: Location) -> [UInt8] {
        take(elk_volume_contents(handle.core, Int32(location.side), Int64(location.directory), item.index)) ?? []
    }

    public func title(side: Int = 0) -> String {
        takeText(elk_volume_title(handle.core, Int32(side))) ?? ""
    }

    /// 0-3: off, load, run, exec.
    public func bootOption(side: Int = 0) -> Int {
        Int(elk_volume_boot_option(handle.core, Int32(side)))
    }
}
