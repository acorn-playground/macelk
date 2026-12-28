import CElk
import Foundation

extension Electron {
    /// Everything about the machine at one cycle. (core/src/state/
    /// electron_state.rs has what that is.)
    public struct Snapshot: Sendable {
        public static var currentVersion: Int { Int(elk_snapshot_current_version()) }

        /// (It never changes, so any thread can use it.)
        final class Handle: @unchecked Sendable {
            let core: OpaquePointer
            init(_ core: OpaquePointer) { self.core = core }
            deinit { elk_snapshot_free(core) }
        }
        let handle: Handle

        public var version: Int { Int(elk_snapshot_version(handle.core)) }
        public var cycles: UInt64 { elk_snapshot_cycles(handle.core) }
        public var hasTape: Bool { elk_snapshot_has_tape(handle.core) }
    }

    public func snapshot() -> Snapshot {
        Snapshot(handle: Snapshot.Handle(elk_machine_snapshot(core)))
    }

    public enum RestoreError: Error, CustomStringConvertible {
        case unsupportedVersion(Int)
        case differentExpansions
        case damaged

        /// Nil if nothing's wrong.
        init?(status: Int32, version: Int64) {
            switch status {
            case 0: return nil
            case 1: self = .unsupportedVersion(Int(version))
            case 2: self = .differentExpansions
            default: self = .damaged
            }
        }

        public var description: String {
            switch self {
            case .unsupportedVersion(let v): "save state version \(v) isn't supported"
            case .differentExpansions: "the save state is from a machine with different expansions"
            case .damaged: "the save state is damaged"
            }
        }
    }

    public func restore(_ snapshot: Snapshot) throws {
        var version: Int64 = 0
        let status = elk_machine_restore(core, snapshot.handle.core, &version)
        mediaChanged()
        if let error = RestoreError(status: status, version: version) { throw error }
    }
}

/// A save state file (.elkstate): everything needed to bring a machine
/// back exactly, including its ROMs and discs (with any unsaved writes).
/// Binary plist, compressed.
public struct SaveStateFile: Sendable {
    public static let fileExtension = "elkstate"

    /// (It never changes, so any thread can use it.)
    private final class Handle: @unchecked Sendable {
        let core: OpaquePointer
        init(_ core: OpaquePointer) { self.core = core }
        deinit { elk_file_free(core) }
    }
    private let handle: Handle

    public enum FileError: Error, LocalizedError {
        case notASaveState
        /// It's a property list, but not the right one.
        case unreadable(String)

        public var errorDescription: String? {
            switch self {
            case .notASaveState: nil
            case .unreadable(let why): why
            }
        }
    }

    /// Captures `machine`'s state.
    public init(_ machine: Electron) {
        handle = Handle(elk_file_new(machine.core, Date().timeIntervalSince1970))
    }

    /// Reads a file that `data()` or `portableData()` wrote.
    public init(data: Data) throws {
        var status: Int32 = 0
        let (file, error) = data.withUnsafeBytes { data in
            withError { elk_file_read(data.bindMemory(to: UInt8.self).baseAddress, data.count, &status, $0) }
        }
        guard let file else { throw status == 1 ? FileError.notASaveState : FileError.unreadable(error) }
        handle = Handle(file)
    }

    public var created: Date { Date(timeIntervalSince1970: elk_file_created(handle.core)) }

    public var configuration: Electron.Configuration {
        take(WireConfiguration.self, elk_file_configuration(handle.core)).configuration
    }

    public var snapshot: Electron.Snapshot {
        Electron.Snapshot(handle: Electron.Snapshot.Handle(elk_file_snapshot(handle.core)))
    }

    /// Builds a machine in this state.
    public func makeMachine() throws -> Electron {
        var status: Int32 = 0, version: Int64 = 0
        guard let machine = elk_file_make_machine(handle.core, now(), &status, &version) else {
            throw Electron.RestoreError(status: status, version: version) ?? .damaged
        }
        return Electron(core: machine, configuration: configuration)
    }

    /// The file: compressed with LZFSE.
    public func data() throws -> Data {
        try data(compressed: true)
    }

    /// The file uncompressed: a binary plist, which every build of MacElk
    /// reads (and the only kind the web's writes).
    public func portableData() throws -> Data {
        try data(compressed: false)
    }

    private func data(compressed: Bool) throws -> Data {
        let (data, error) = withError { elk_file_data(handle.core, compressed, $0) }
        guard let data = takeData(data) else { throw FileError.unreadable(error) }
        return data
    }
}
