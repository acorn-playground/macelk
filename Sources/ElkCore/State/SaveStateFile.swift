#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

/// A save state file (.elkstate): everything needed to bring a machine
/// back exactly, including its ROMs and discs (with any unsaved writes). Binary plist,
/// compressed.
public struct SaveStateFile: Codable, Sendable {
    public static let fileExtension = "elkstate"
    static let magic = "macelk save state"

    var format = Self.magic
    public var created: Date
    public var configuration: Electron.Configuration
    public var snapshot: Electron.Snapshot

    public enum FileError: Error {
        case notASaveState
    }

    /// Captures `machine`'s state.
    public init(_ machine: Electron) {
        created = Date()
        configuration = machine.configuration
        snapshot = machine.snapshot()
    }

    /// Builds a machine in this state.
    public func makeMachine() throws -> Electron {
        let machine = Electron(configuration: configuration)
        // The snapshot includes the discs, exactly.
        try machine.restore(snapshot)
        return machine
    }

    /// The file: compressed with LZFSE (the Compression framework's), or
    /// on WebAssembly, the plain binary plist that `portableData()` gives.
    public func data() throws -> Data {
        #if os(WASI)
        return try portableData()
        #else
        return try (portableData() as NSData).compressed(using: .lzfse) as Data
        #endif
    }

    /// The file uncompressed: a binary plist, which every build of MacElk
    /// reads (and the only kind it can write without the Compression
    /// framework).
    public func portableData() throws -> Data {
        let encoder = PropertyListEncoder()
        encoder.outputFormat = .binary
        return try encoder.encode(self)
    }

    /// Reads a file that `data()` or `portableData()` wrote.
    public init(data: Data) throws {
        var plist = data
        if !data.starts(with: Array("bplist".utf8)) {
            #if os(WASI)
            // (LZFSE needs the Compression framework.)
            throw FileError.notASaveState
            #else
            guard let decompressed = try? (data as NSData).decompressed(using: .lzfse) as Data else {
                throw FileError.notASaveState
            }
            plist = decompressed
            #endif
        }
        self = try PropertyListDecoder().decode(SaveStateFile.self, from: plist)
        guard format == Self.magic else { throw FileError.notASaveState }
    }
}

