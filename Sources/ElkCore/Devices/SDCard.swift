// An SD card in SPI mode, a byte at a time, as MMFS drives one: SDHC
// (block addressed), with the commands MMFS and its kin use. After the SD
// Association's Physical Layer Simplified Specification.
//
// What's on the card is kept by an `SDCardStorage` (a file, as the app has
// it): not in save states (cards are big), so rewinding doesn't undo
// writes.

/// Where an SD card's blocks are kept.
public protocol SDCardStorage: AnyObject {
    /// 512-byte blocks.
    var blockCount: Int { get }
    func readBlock(_ index: Int) -> [UInt8]
    func writeBlock(_ index: Int, _ bytes: [UInt8])
}

/// An SD card's blocks in memory.
public final class MemorySDCardStorage: SDCardStorage {
    public private(set) var bytes: [UInt8]

    public init(bytes: [UInt8]) {
        self.bytes = bytes + [UInt8](repeating: 0, count: (512 - bytes.count % 512) % 512)
    }

    public var blockCount: Int { bytes.count / 512 }

    public func readBlock(_ index: Int) -> [UInt8] {
        guard index < blockCount else { return [UInt8](repeating: 0, count: 512) }
        return Array(bytes[index * 512..<index * 512 + 512])
    }

    public func writeBlock(_ index: Int, _ bytes: [UInt8]) {
        guard index < blockCount, bytes.count == 512 else { return }
        self.bytes.replaceSubrange(index * 512..<index * 512 + 512, with: bytes)
    }
}

public final class SDCard {
    public var storage: SDCardStorage?

    /// Not yet through ACMD41.
    var idle = true
    /// The last command was CMD55: this one's an application command.
    var appCommand = false
    var command: [UInt8] = []
    /// Bytes queued to send.
    var output: [UInt8] = []
    var outputIndex = 0

    enum Receiving {
        case none
        /// CMD24: waiting for the data token, then 512 bytes and the CRC.
        case block(index: Int, multiple: Bool)
    }
    var receiving = Receiving.none
    var received: [UInt8] = []
    var waitingForToken = false
    /// CMD18: the next block to send once the queued one's gone.
    var readingFrom: Int?

    public init(storage: SDCardStorage? = nil) {
        self.storage = storage
    }

    /// Chip select released: what's half done is forgotten.
    public func deselect() {
        command = []
    }

    /// One byte each way.
    public func exchange(_ input: UInt8) -> UInt8 {
        let reply = nextOutput()
        if case .block = receiving {
            receive(input)
        } else if command.isEmpty {
            if input & 0xC0 == 0x40 { command = [input] }
        } else {
            command.append(input)
            if command.count == 6 {
                let bytes = command
                command = []
                perform(bytes)
            }
        }
        return reply
    }

    func nextOutput() -> UInt8 {
        if outputIndex < output.count {
            let byte = output[outputIndex]
            outputIndex += 1
            if outputIndex == output.count, let next = readingFrom {
                // Multiple block read: the next block follows.
                queueBlock(next, after: [0xFF])
                readingFrom = next + 1
            }
            return byte
        }
        return 0xFF
    }

    func reply(_ bytes: [UInt8]) {
        // One byte's wait (Ncr), then the response.
        output = [0xFF] + bytes
        outputIndex = 0
    }

    func r1(_ extra: UInt8 = 0) -> UInt8 { (idle ? 0x01 : 0x00) | extra }

    func queueBlock(_ index: Int, after prefix: [UInt8]) {
        let data = storage?.readBlock(index) ?? [UInt8](repeating: 0, count: 512)
        output = prefix + [0xFF, 0xFE] + data + [0xFF, 0xFF]
        outputIndex = 0
    }

    func perform(_ bytes: [UInt8]) {
        let index = Int(bytes[0] & 0x3F)
        let argument = Int(bytes[1]) << 24 | Int(bytes[2]) << 16 | Int(bytes[3]) << 8 | Int(bytes[4])
        let app = appCommand
        appCommand = false
        guard storage != nil || index == 0 else {
            reply([0x04 | r1()])
            return
        }
        switch (app, index) {
        case (_, 0):
            // GO_IDLE_STATE.
            idle = true
            readingFrom = nil
            receiving = .none
            reply([0x01])
        case (_, 8):
            // SEND_IF_COND: 2.7-3.6V, the check pattern echoed.
            reply([r1(), 0x00, 0x00, UInt8(argument >> 8 & 0x0F), UInt8(argument & 0xFF)])
        case (_, 55):
            appCommand = true
            reply([r1()])
        case (true, 41):
            idle = false
            reply([0x00])
        case (false, 1):
            // SEND_OP_COND, as MMC: the same.
            idle = false
            reply([0x00])
        case (_, 58):
            // READ_OCR: powered up, high capacity, 3.2-3.4V.
            reply([r1(), 0xC0, 0xFF, 0x80, 0x00])
        case (_, 16):
            // SET_BLOCKLEN: only 512 makes sense for SDHC; accepted.
            reply([r1()])
        case (_, 9):
            queueRegister(csd())
        case (_, 10):
            queueRegister([0x4D, 0x45, 0x4D, 0x61, 0x63, 0x45, 0x6C, 0x6B, 0x10, 0, 0, 0, 1, 0x01, 0x6A, 0x01])
        case (_, 13):
            reply([r1(), 0x00])
        case (_, 12):
            // STOP_TRANSMISSION: a stuff byte, then R1 and a moment busy.
            readingFrom = nil
            output = [0xFF, 0xFF, r1(), 0x00, 0xFF]
            outputIndex = 0
        case (_, 17):
            guard argument < storage!.blockCount else { reply([0x40 | r1()]); return }
            queueBlock(argument, after: [0xFF, r1()])
        case (_, 18):
            guard argument < storage!.blockCount else { reply([0x40 | r1()]); return }
            queueBlock(argument, after: [0xFF, r1()])
            readingFrom = argument + 1
        case (_, 24), (_, 25):
            guard argument < storage!.blockCount else { reply([0x40 | r1()]); return }
            receiving = .block(index: argument, multiple: index == 25)
            waitingForToken = true
            received = []
            reply([r1()])
        case (true, 23), (true, 22), (true, 51), (true, 13):
            // Erase counts and such: accepted, nothing to say.
            reply([r1()])
        case (_, 59):
            // CRC_ON_OFF: CRCs aren't checked anyway.
            reply([r1()])
        default:
            reply([0x04 | r1()])
        }
    }

    func receive(_ input: UInt8) {
        guard case .block(let index, let multiple) = receiving else { return }
        if waitingForToken {
            switch input {
            case 0xFE where !multiple, 0xFC where multiple:
                waitingForToken = false
                received = []
            case 0xFD where multiple:
                // Stop: a moment busy.
                receiving = .none
                output = [0xFF, 0x00, 0xFF]
                outputIndex = 0
            default:
                break
            }
            return
        }
        received.append(input)
        // 512 bytes and two of CRC.
        if received.count == 514 {
            storage?.writeBlock(index, Array(received.prefix(512)))
            // Data accepted, then busy for a moment.
            output = [0x05, 0x00, 0x00, 0xFF]
            outputIndex = 0
            if multiple {
                receiving = .block(index: index + 1, multiple: true)
                waitingForToken = true
            } else {
                receiving = .none
            }
        }
    }

    func queueRegister(_ bytes: [UInt8]) {
        output = [0xFF, r1(), 0xFF, 0xFE] + bytes + [0xFF, 0xFF]
        outputIndex = 0
    }

    /// CSD version 2 (SDHC): the size as C_SIZE, in 512K units.
    func csd() -> [UInt8] {
        let size = max(1, (storage?.blockCount ?? 0) / 1024) - 1
        return [0x40, 0x0E, 0x00, 0x32, 0x5B, 0x59, 0x00,
                UInt8(size >> 16 & 0x3F), UInt8(size >> 8 & 0xFF), UInt8(size & 0xFF),
                0x7F, 0x80, 0x0A, 0x40, 0x00, 0x01]
    }

    public struct State: Codable, Sendable {
        var idle: Bool
    }

    public var state: State { State(idle: idle) }

    public func restore(_ state: State) {
        idle = state.idle
        command = []
        output = []
        outputIndex = 0
        receiving = .none
        readingFrom = nil
        appCommand = false
    }
}
