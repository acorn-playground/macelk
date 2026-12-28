import CElk

/// A lock-free ring of samples, from one thread to another: the machine's
/// thread writes, the audio thread reads.
public final class SampleRing: @unchecked Sendable {
    let core: OpaquePointer
    public let capacity: Int

    public init(capacity: Int) {
        self.capacity = capacity
        core = elk_ring_new(max(1, capacity))
    }

    deinit {
        elk_ring_free(core)
    }

    /// Samples waiting to be read.
    public var count: Int { elk_ring_count(core) }

    /// Adds a sample, or drops it if there's no room.
    public func write(_ sample: Float) {
        elk_ring_write(core, sample)
    }

    /// Reads up to a buffer's worth of samples. Returns how many.
    public func read(into buffer: UnsafeMutableBufferPointer<Float>) -> Int {
        elk_ring_read(core, buffer.baseAddress, buffer.count)
    }

    /// Drops what's waiting (the reader may do this).
    public func discardAll() {
        elk_ring_discard_all(core)
    }
}
