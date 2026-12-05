#if os(WASI)
import FoundationEssentials
#else
import Foundation
#endif

extension Electron {
    /// Everything about a running machine, for save states and rewind.
    /// Restoring it into a machine with the same configuration continues
    /// exactly, cycle for cycle. (ROMs, the TV and audio outputs aren't
    /// included; discs and tapes are, with any writes.)
    public struct Snapshot: Codable, Sendable {
        public static let currentVersion = 1
        public var version = Self.currentVersion

        public var cycles: UInt64
        var cpu: M6502.Snapshot
        var ula: ElectronULA
        var ram: Data
        var fastRAM: Data
        var mrbMapped: Bool
        var inVDUDrivers: Bool
        var stalled: Bool
        var stallForRAM: Bool
        var unit: VideoUnit
        var keyColumns: InlineArray<14, UInt8>
        var keyEvents: [KeyEvent]
        var breakHeld: Bool
        var paste: Paste?
        var tape: Tape.State?
        var lastMotor: Bool
        var expansions: [DeviceState]

        /// Whether the snapshot has a tape in the recorder.
        public var hasTape: Bool { tape != nil }
    }

    public func snapshot() -> Snapshot {
        Snapshot(cycles: cycles, cpu: cpu.snapshot, ula: ula,
                 ram: Data(bytes: ram, count: 0x8000), fastRAM: Data(bytes: fastRAM, count: 0x8000),
                 mrbMapped: mrbMapped, inVDUDrivers: inVDUDrivers, stalled: stalled, stallForRAM: stallForRAM,
                 unit: unit, keyColumns: keyColumns, keyEvents: keyEvents, breakHeld: breakHeld, paste: paste,
                 tape: tape?.state, lastMotor: lastMotor, expansions: expansions.map(\.savedState))
    }

    public enum RestoreError: Error, CustomStringConvertible {
        case unsupportedVersion(Int)
        case differentExpansions

        public var description: String {
            switch self {
            case .unsupportedVersion(let v): "save state version \(v) isn't supported"
            case .differentExpansions: "the save state is from a machine with different expansions"
            }
        }
    }

    public func restore(_ s: Snapshot) throws {
        guard s.version == Snapshot.currentVersion else { throw RestoreError.unsupportedVersion(s.version) }
        guard s.expansions.count == expansions.count else { throw RestoreError.differentExpansions }
        cycles = s.cycles
        cpu.restore(s.cpu)
        ula = s.ula
        s.ram.withUnsafeBytes { ram.update(from: $0.bindMemory(to: UInt8.self).baseAddress!, count: min(s.ram.count, 0x8000)) }
        s.fastRAM.withUnsafeBytes {
            fastRAM.update(from: $0.bindMemory(to: UInt8.self).baseAddress!, count: min(s.fastRAM.count, 0x8000))
        }
        mrbMapped = s.mrbMapped
        inVDUDrivers = s.inVDUDrivers
        stalled = s.stalled
        stallForRAM = s.stallForRAM
        unit = s.unit
        keyColumns = s.keyColumns
        keyEvents = s.keyEvents
        breakHeld = s.breakHeld
        paste = s.paste
        if let state = s.tape {
            if let tape {
                tape.restore(state)
            } else {
                tape = Tape(state: state)
            }
        } else {
            tape = nil
        }
        lastMotor = s.lastMotor
        lastFieldCount = ula.fieldCount
        for (expansion, state) in zip(expansions, s.expansions) {
            expansion.restore(state)
        }
        updateOpcodeHooks()
        // Restoring from outside starts a new history.
        if let rewinder, !rewinder.isReplaying {
            rewinder.reset()
        }
    }
}
