import CElk

/// A cassette. (core/src/tape)
///
/// While it's in a machine it's the machine's, and this is a way to look at
/// it; out of one, it's this.
public final class Tape {
    enum Place {
        /// Out of a machine (nil: it's gone, as a rewind to before it went
        /// in leaves it).
        case own(OpaquePointer?)
        case machine(Electron)
    }

    private var owned: OpaquePointer?
    private unowned(unsafe) var machine: Electron?

    /// (The machine lets go of its tape before it goes itself.)
    var place: Place {
        get { machine.map(Place.machine) ?? .own(owned) }
        set {
            switch newValue {
            case .own(let tape): (owned, machine) = (tape, nil)
            case .machine(let machine): (owned, self.machine) = (nil, machine)
            }
        }
    }

    init(_ tape: OpaquePointer) {
        owned = tape
    }

    init(in machine: Electron) {
        self.machine = machine
    }

    deinit {
        if let owned { elk_tape_free(owned) }
    }

    private var core: OpaquePointer? { machine.map { elk_machine_tape($0.core) } ?? owned }

    /// Lets go of the tape, for `taker` to have. (Another machine keeps a
    /// copy, as if both had it.)
    func give(to taker: Electron) -> OpaquePointer? {
        guard let machine else {
            defer { owned = nil }
            return owned
        }
        let copy = elk_machine_tape(machine.core).map { tape in
            let state = elk_tape_state(tape)
            defer { elk_tape_state_free(state) }
            return elk_tape_from_state(state)
        }
        if machine !== taker { machine.forgetTape() }
        return copy
    }

    /// How long it is, in seconds.
    public var duration: Double { core.map(elk_tape_duration) ?? 0 }
    /// How far through it is, in seconds.
    public var elapsed: Double { core.map(elk_tape_elapsed) ?? 0 }
    public var isAtEnd: Bool { core.map(elk_tape_is_at_end) ?? true }

    /// What's on a tape, and where it's got to: a value, for handing to
    /// another thread.
    public struct State: Sendable {
        final class Handle: @unchecked Sendable {
            let core: OpaquePointer
            init(_ core: OpaquePointer) { self.core = core }
            deinit { elk_tape_state_free(core) }
        }
        let handle: Handle?
    }

    public var state: State { State(handle: core.map { State.Handle(elk_tape_state($0)) }) }

    public init(state: State) {
        owned = state.handle.map { elk_tape_from_state($0.core) }
    }
}

/// UEF tape images.
public enum UEF {
    public enum Error: Swift.Error, Equatable {
        case notUEF
        case badGzip
        /// A chunk (its ID) runs off the end of the file.
        case truncated(chunk: UInt16)
    }

    /// The tape in a UEF file, gzipped or not.
    public static func tape(_ file: [UInt8]) throws(Error) -> Tape {
        var status: Int32 = 0, chunk: UInt16 = 0
        if let tape = elk_tape_from_uef(file, file.count, &status, &chunk) { return Tape(tape) }
        throw status == 1 ? .notUEF : status == 2 ? .badGzip : .truncated(chunk: chunk)
    }
}

/// CSW (Compressed Square Wave) tape images.
public enum CSW {
    public enum Error: Swift.Error, Equatable {
        case notCSW
        case unsupported
        case badData
    }

    public static func tape(_ file: [UInt8]) throws(Error) -> Tape {
        var status: Int32 = 0
        if let tape = elk_tape_from_csw(file, file.count, &status) { return Tape(tape) }
        throw status == 1 ? .notCSW : status == 2 ? .unsupported : .badData
    }
}

/// Keeps what a machine saves to tape, as a UEF.
public final class TapeRecorder {
    let core: OpaquePointer

    public init() {
        core = elk_recorder_new()
    }

    deinit {
        elk_recorder_free(core)
    }

    /// Bytes recorded so far.
    public var byteCount: Int { elk_recorder_byte_count(core) }

    /// The recording as a UEF file.
    public func uef() -> [UInt8] {
        take(elk_recorder_uef(core)) ?? []
    }
}
