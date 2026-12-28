// What's on an SD card is kept by an `SDCardStorage` (a file, as the app has
// it): not in save states (cards are big), so rewinding doesn't undo writes.
// (The card itself is core/src/devices/sd_card.rs.)

import CElk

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

/// A card's storage, for the core to call. (The machine keeps it for as long
/// as the card's in.)
final class SDCardContext {
    private let storage: SDCardStorage

    init(_ storage: SDCardStorage) {
        self.storage = storage
    }

    var callbacks: elk_sd_card {
        elk_sd_card(
            context: Unmanaged.passUnretained(self).toOpaque(),
            block_count: { SDCardContext.at($0).storage.blockCount },
            read: { context, index, block in
                let bytes = SDCardContext.at(context).storage.readBlock(index)
                for (i, byte) in bytes.prefix(512).enumerated() { block[i] = byte }
            },
            write: { context, index, block in
                SDCardContext.at(context).storage.writeBlock(index, [UInt8](UnsafeBufferPointer(start: block, count: 512)))
            })
    }

    private static func at(_ context: UnsafeMutableRawPointer) -> SDCardContext {
        Unmanaged.fromOpaque(context).takeUnretainedValue()
    }
}
