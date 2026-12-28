// What a host sees of the expansions. (They're in core/src/expansions.)

/// Acorn's Plus 1: two cartridge slots, an analogue port and a printer port.
public final class Plus1 {
    unowned(unsafe) var machine: Electron!
    /// What's in the slots: front, then rear.
    public let slots: [Cartridge?]

    /// Gets each byte sent to the printer. (`cycles` is when it was, while
    /// this is called.)
    public var onPrinterByte: ((UInt8) -> Void)? {
        didSet { machine.listen() }
    }

    init(_ cartridges: [Electron.CartridgeKind?]) {
        slots = (0..<2).map { slot in
            cartridges.indices.contains(slot) ? cartridges[slot].map(Cartridge.init) : nil
        }
    }
}

/// A cartridge in a slot.
public struct Cartridge {
    public let kind: Electron.CartridgeKind
    public var name: String { kind.name }
}

/// First Byte's printer interface.
public final class FirstBytePrinter {
    unowned(unsafe) var machine: Electron!

    /// As the Plus 1's.
    public var onPrinterByte: ((UInt8) -> Void)? {
        didSet { machine.listen() }
    }
}
