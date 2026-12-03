// Saving to tape: what the ULA sends in cassette out mode, made into a UEF
// file. The OS writes a byte at a time at 1200 baud with carrier tone
// between blocks; the bytes arrive here with the time they were written,
// and a gap longer than a byte or two (or the motor stopping) separates
// blocks. Each block becomes carrier (chunk &0110, for as long as the
// gap before it, up to five seconds) and data (&0100, 8N1); the motor
// being off becomes silence (&0112).

public final class TapeRecorder {
    /// 2MHz cycles: a byte at 1200 baud (10 bits) takes 16,667, so a gap
    /// of twice that ends a block.
    static let blockGap: UInt64 = 33_334
    /// The longest carrier written (2400Hz cycles): five seconds.
    static let maxCarrier = 2400 * 5

    struct Block {
        /// Carrier before it, in 2400Hz cycles.
        var carrier: Int
        /// Silence before the carrier (the motor was off), in seconds.
        var silence: Double
        var bytes: [UInt8]
    }

    private var blocks: [Block] = []
    private var lastByteCycle: UInt64?
    private var motorOnCycle: UInt64 = 0
    private var motorOffCycle: UInt64?

    public init() {}

    /// Bytes recorded so far.
    public var byteCount: Int { blocks.reduce(0) { $0 + $1.bytes.count } }

    /// The motor switched on or off at `cycle`.
    public func motor(_ on: Bool, at cycle: UInt64) {
        if on {
            motorOnCycle = cycle
        } else {
            motorOffCycle = cycle
            lastByteCycle = nil
        }
    }

    /// A byte written to tape at `cycle`.
    public func byte(_ value: UInt8, at cycle: UInt64) {
        if let last = lastByteCycle, cycle - last < Self.blockGap, !blocks.isEmpty {
            blocks[blocks.count - 1].bytes.append(value)
        } else {
            // Carrier since the last byte, or since the motor started.
            let since = max(lastByteCycle ?? motorOnCycle, motorOnCycle)
            let carrier = min(Self.maxCarrier, Int((cycle - min(since, cycle)) * 2400 / 2_000_000))
            var silence = 0.0
            if let off = motorOffCycle, !blocks.isEmpty {
                silence = min(5, Double(motorOnCycle - min(off, motorOnCycle)) / 2_000_000)
                motorOffCycle = nil
            }
            blocks.append(Block(carrier: max(carrier, 1), silence: silence, bytes: [value]))
        }
        lastByteCycle = cycle
    }

    /// What's been recorded, as a UEF file.
    public func uef() -> [UInt8] {
        var chunks: [UEF.Chunk] = []
        for block in blocks {
            if block.silence > 0 {
                // In 1/2400ths of a second (1/(2 × 1200 baud)).
                let units = UInt16(min(65535, block.silence * 2400))
                chunks.append(UEF.Chunk(id: 0x0112, data: [UInt8(units & 0xFF), UInt8(units >> 8)]))
            }
            var carrier = block.carrier
            while carrier > 0 {
                let part = min(carrier, 65535)
                chunks.append(UEF.Chunk(id: 0x0110, data: [UInt8(part & 0xFF), UInt8(part >> 8)]))
                carrier -= part
            }
            chunks.append(UEF.Chunk(id: 0x0100, data: block.bytes))
        }
        // A little carrier to end on, as a recorder runs on.
        chunks.append(UEF.Chunk(id: 0x0110, data: [0x60, 0x09]))
        return UEF.file(chunks)
    }
}
