// Rewind: go back to any cycle in the last minute or so. (core/src/state/
// rewinder.rs has how it's done.)
//
// Seeking keeps the history, so it's possible to go back and forward again;
// running on after a seek (or any new input) discards what came after.

import CElk

public struct Rewinder {
    let machine: Electron

    /// A cycle there's a snapshot of.
    public struct Point {
        let machine: Electron
        public let cycle: UInt64

        /// The TV picture then, at a quarter size (or empty).
        public var thumbnail: [UInt32] {
            let size = Rewinder.thumbnailWidth * Rewinder.thumbnailHeight
            return [UInt32](unsafeUninitializedCapacity: size) { buffer, used in
                used = elk_rewind_thumbnail(machine.core, cycle, buffer.baseAddress!)
            }
        }
    }

    public static let thumbnailWidth = Int(elk_rewind_thumbnail_width())
    public static let thumbnailHeight = Int(elk_rewind_thumbnail_height())

    public var points: [Point] {
        let count = elk_rewind_point_count(machine.core)
        let cycles = [UInt64](unsafeUninitializedCapacity: count) { buffer, used in
            elk_rewind_cycles(machine.core, buffer.baseAddress, count)
            used = count
        }
        return cycles.map { Point(machine: machine, cycle: $0) }
    }

    public var earliestCycle: UInt64? { points.first?.cycle }

    public enum SeekError: Error, CustomStringConvertible {
        case tooEarly(earliest: UInt64?)

        public var description: String {
            switch self {
            case .tooEarly(let earliest):
                earliest.map { "can only go back to cycle \($0)" } ?? "no history yet"
            }
        }
    }

    /// Puts the machine in the state it was in at `cycle` (at most the
    /// current cycle, or a later one recorded before a previous seek).
    public func seek(to cycle: UInt64) throws(SeekError) {
        var earliest: UInt64 = 0
        let status = elk_rewind_seek(machine.core, cycle, &earliest)
        machine.mediaChanged()
        machine.tellHost()
        if status != 0 { throw .tooEarly(earliest: status == 1 ? earliest : nil) }
    }
}

extension Electron {
    /// Rewind history, if it's being kept (see `enableRewind`).
    public var rewinder: Rewinder? {
        elk_rewind_is_enabled(core) ? Rewinder(machine: self) : nil
    }

    /// Starts keeping rewind history.
    public func enableRewind(seconds: Double = 60, interval: Double = 0.25) {
        elk_rewind_enable(core, seconds, interval)
    }
}
