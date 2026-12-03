import ElkCore
import Foundation

/// An SD card image file, read and written in place a block at a time (an
/// image can be gigabytes). Read only if the file can't be written.
final class FileSDCardStorage: SDCardStorage {
    private let handle: FileHandle
    private let writable: Bool
    let blockCount: Int

    init?(url: URL) {
        if let handle = try? FileHandle(forUpdating: url) {
            self.handle = handle
            writable = true
        } else if let handle = try? FileHandle(forReadingFrom: url) {
            self.handle = handle
            writable = false
        } else {
            return nil
        }
        let size = (try? handle.seekToEnd()) ?? 0
        blockCount = Int(size / 512)
    }

    deinit {
        try? handle.close()
    }

    func readBlock(_ index: Int) -> [UInt8] {
        guard index < blockCount,
              (try? handle.seek(toOffset: UInt64(index) * 512)) != nil,
              let data = try? handle.read(upToCount: 512), data.count == 512 else {
            return [UInt8](repeating: 0, count: 512)
        }
        return [UInt8](data)
    }

    func writeBlock(_ index: Int, _ bytes: [UInt8]) {
        guard writable, index < blockCount, bytes.count == 512,
              (try? handle.seek(toOffset: UInt64(index) * 512)) != nil else { return }
        try? handle.write(contentsOf: Data(bytes))
    }
}
