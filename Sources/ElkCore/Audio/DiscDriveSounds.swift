import CElk

/// One drive type's samples, mono, at their own rate.
public struct DiscDriveSounds: Sendable {
    public enum Sound: Int, CaseIterable, Sendable {
        case spinStartLoaded, spinStartEmpty, spinLoaded, spinEmpty, spinEnd
        case step, seek2ms, seek6ms, seek12ms, seek20ms
    }

    /// (They never change, so any thread can use them.)
    final class Handle: @unchecked Sendable {
        let core: OpaquePointer
        init(_ core: OpaquePointer) { self.core = core }
        deinit { elk_sounds_free(core) }
    }
    let handle: Handle
    public let rate: Double

    /// `samples` has one array for each of `Sound`'s cases, in order.
    public init(rate: Double, samples: [[Float]]) {
        guard let core = elk_sounds_new(rate, samples.flatMap(\.self), samples.map(\.count), samples.count) else {
            preconditionFailure("one sample for each sound")
        }
        handle = Handle(core)
        self.rate = rate
    }

    /// A 16-bit PCM WAV file's first channel and rate.
    public static func decodeWAV(_ bytes: [UInt8]) -> (rate: Double, samples: [Float])? {
        var rate = 0.0
        guard let samples = take(elk_sounds_decode_wav(bytes, bytes.count, &rate)) else { return nil }
        return (rate, samples.withUnsafeBytes { bytes in
            (0..<bytes.count / 4).map { bytes.loadUnaligned(fromByteOffset: $0 * 4, as: Float.self) }
        })
    }
}
