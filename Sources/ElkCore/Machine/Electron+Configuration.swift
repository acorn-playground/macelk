import CElk
import Foundation

extension Electron {
    public struct ROMSet: Sendable, Equatable, Codable {
        public var os: [UInt8]
        public var basic: [UInt8]
        public var plus1: [UInt8]?
        public var adfs: [UInt8]?
        public var dfs: [UInt8]?
        public var mrbOS: [UInt8]?
        public var soundExpansion: [UInt8]?
        /// The 6502 Second Processor's Tube OS (Tube 1.10).
        public var tubeClient: [UInt8]?

        public init(os: [UInt8], basic: [UInt8], plus1: [UInt8]? = nil, adfs: [UInt8]? = nil, dfs: [UInt8]? = nil,
                    mrbOS: [UInt8]? = nil, soundExpansion: [UInt8]? = nil, tubeClient: [UInt8]? = nil) {
            self.tubeClient = tubeClient
            self.os = os
            self.basic = basic
            self.plus1 = plus1
            self.adfs = adfs
            self.dfs = dfs
            self.mrbOS = mrbOS
            self.soundExpansion = soundExpansion
        }
    }

    /// Faster RAM fitted inside the case.
    public enum MemoryUpgrade: String, Sendable, Codable, CaseIterable {
        case none
        /// A Slogger or Elektuur Turbo board: the bottom 8K (the OS's
        /// workspace, the stack, page zero) in fast RAM of its own.
        case turbo
        /// Slogger's Master RAM Board in Turbo mode: the bottom 12K fast.
        case masterRAMBoardTurbo
        /// The Master RAM Board in 64K (shadow) mode: everything but the
        /// screen in 32K of its own, so BASIC has 28K in every mode. Its
        /// OS 3.00 replaces OS 1.00.
        case masterRAMBoardShadow

        public var usesMasterRAMBoard: Bool { self == .masterRAMBoardTurbo || self == .masterRAMBoardShadow }
    }

    /// What's in a cartridge slot.
    public enum CartridgeKind: Sendable, Equatable, Codable {
        /// A ROM cartridge: one image (8K, 16K or 32K), or the two halves.
        case rom(name: String, lower: [UInt8]?, upper: [UInt8]?)
        /// Complex Software Systems' Sound Expansion.
        case soundExpansion
        /// ACP's Advanced Battery-backed RAM (32K), with what it held.
        case batteryBackedRAM(contents: [UInt8]?)
        /// ACP's Advanced Quarter Meg RAM (256K).
        case quarterMegRAM
        /// Acorn's Tube interface with a 6502 Second Processor, and the
        /// Electron Tube host ROM (elk-tube-1.21.rom) if there is one.
        case tube(hostROM: [UInt8]?)
        /// A disc interface cartridge, with its DFS ROM (8K, 16K or 32K).
        case disc(DiscCartridge.Model, rom: [UInt8])
        /// The Mega Games Cartridge, with its flash image (up to 4MB).
        case megaGames(image: [UInt8])
        /// Slogger's Stop Press 64, with its ROMs.
        case stopPress64(rom: [UInt8])
        /// Slogger's Click, with its ROM and what its RAM held.
        case click(rom: [UInt8], ram: [UInt8]?)
        /// RAMTOP Retro's ElkSD-Plus 1, with its MMFS ROM (the card is
        /// `sdCardStorage`).
        case elkSD(rom: [UInt8])

        public var name: String {
            switch self {
            case .rom(let name, _, _): name
            case .soundExpansion: "Sound Expansion"
            case .batteryBackedRAM: "Advanced Battery-backed RAM"
            case .quarterMegRAM: "Advanced Quarter Meg RAM"
            case .tube: "Tube Interface"
            case .disc(let model, _): model.displayName
            case .megaGames: "Mega Games Cartridge"
            case .stopPress64: "Stop Press 64"
            case .click: "Click"
            case .elkSD: "ElkSD-Plus 1"
            }
        }
    }

    /// A joystick interface on the expansion port (other than the Plus 1's
    /// analogue port).
    public enum JoystickInterface: String, Sendable, Codable, CaseIterable {
        /// First Byte's: one digital joystick at &FCC0.
        case firstByte
    }

    /// A printer interface on the expansion port (other than the Plus 1's).
    public enum PrinterInterface: String, Sendable, Codable, CaseIterable {
        /// First Byte's: a Centronics port at &FC71.
        case firstByte
    }

    /// The disc filing systems a Plus 3 has.
    public enum DiscFilingSystem: String, Sendable, Codable, CaseIterable {
        /// Acorn's ADFS 1.00, as the Plus 3 came.
        case adfs
        /// ADFS, with ACP's 1770 DFS 2.20 too (in page 3) for DFS discs.
        case adfsAndDFS
    }

    public struct Configuration: Sendable, Equatable, Codable {
        public var memory: MemoryUpgrade = .none
        public var plus1 = false
        /// The Plus 1's slots: front (SK1), then rear (SK2).
        public var cartridges: [CartridgeKind?] = [nil, nil]
        /// A Plus 3, with these filing systems; nil if none.
        public var plus3: DiscFilingSystem?
        /// A digital joystick interface; nil if none.
        public var joystickInterface: JoystickInterface?
        /// A printer interface; nil if none.
        public var printerInterface: PrinterInterface?
        /// Sideways ROM and RAM sockets (a ROMBox); none if empty.
        public var romBox: [ROMBox.Socket] = []
        public var roms: ROMSet

        public init(roms: ROMSet, memory: MemoryUpgrade = .none, plus1: Bool = false,
                    cartridges: [CartridgeKind?] = [nil, nil], plus3: DiscFilingSystem? = nil,
                    joystickInterface: JoystickInterface? = nil, romBox: [ROMBox.Socket] = []) {
            self.roms = roms
            self.memory = memory
            self.plus1 = plus1
            self.cartridges = cartridges
            self.plus3 = plus3
            self.joystickInterface = joystickInterface
            self.romBox = romBox
        }
    }
}

/// A disc interface cartridge.
public enum DiscCartridge {
    public enum Model: String, Codable, Sendable, CaseIterable {
        case ap34
        case pegasus400
        case solidiskEFS

        public var displayName: String {
            switch self {
            case .ap34: "P.R.E.S. Advanced Plus 3/4"
            case .pegasus400: "Slogger Pegasus 400"
            case .solidiskEFS: "Solidisk EFS"
            }
        }
    }
}

/// Sideways ROM (and RAM) sockets on the expansion port: Slogger's ROMBox
/// and its kind.
public enum ROMBox {
    public struct Socket: Sendable, Equatable, Codable {
        /// The page, 0-7 or 12-15.
        public var page: UInt8
        /// The ROM's name, or "RAM".
        public var name: String
        /// 16K: the ROM (an 8K one appears twice), or RAM's contents.
        public var image: [UInt8]
        public var writable: Bool

        public init(page: UInt8, name: String, image: [UInt8]) {
            self.page = page
            self.name = name
            self.image = take(elk_rom_box_image(image, image.count)) ?? []
            writable = false
        }

        /// 16K of sideways RAM.
        public init(ramAt page: UInt8) {
            self.page = page
            name = "RAM"
            image = [UInt8](repeating: 0, count: 0x4000)
            writable = true
        }
    }
}

// MARK: To and from the core

/// A configuration as it crosses to the core, with images as data. (See
/// ffi/src/wire.rs.)
struct WireConfiguration: Codable {
    struct Cartridge: Codable {
        var kind: String
        var name: String?
        var model: DiscCartridge.Model?
        var first: Data?
        var second: Data?
    }

    struct Socket: Codable {
        var page: UInt8
        var name: String
        var image: Data
        var writable: Bool
    }

    struct ROMs: Codable {
        var os: Data
        var basic: Data
        var plus1: Data?
        var adfs: Data?
        var dfs: Data?
        var mrbOS: Data?
        var soundExpansion: Data?
        var tubeClient: Data?
    }

    var memory: Electron.MemoryUpgrade
    var plus1: Bool
    var cartridges: [Cartridge]
    var plus3: Electron.DiscFilingSystem?
    var joystickInterface: Electron.JoystickInterface?
    var printerInterface: Electron.PrinterInterface?
    var romBox: [Socket]
    var roms: ROMs
}

extension WireConfiguration {
    init(_ c: Electron.Configuration) {
        memory = c.memory
        plus1 = c.plus1
        cartridges = c.cartridges.map(Cartridge.init)
        plus3 = c.plus3
        joystickInterface = c.joystickInterface
        printerInterface = c.printerInterface
        romBox = c.romBox.map { Socket(page: $0.page, name: $0.name, image: Data($0.image), writable: $0.writable) }
        roms = ROMs(os: Data(c.roms.os), basic: Data(c.roms.basic), plus1: c.roms.plus1.map { Data($0) },
                    adfs: c.roms.adfs.map { Data($0) }, dfs: c.roms.dfs.map { Data($0) }, mrbOS: c.roms.mrbOS.map { Data($0) },
                    soundExpansion: c.roms.soundExpansion.map { Data($0) }, tubeClient: c.roms.tubeClient.map { Data($0) })
    }

    var configuration: Electron.Configuration {
        func bytes(_ data: Data?) -> [UInt8]? { data.map { [UInt8]($0) } }
        var c = Electron.Configuration(
            roms: Electron.ROMSet(os: [UInt8](roms.os), basic: [UInt8](roms.basic), plus1: bytes(roms.plus1),
                                  adfs: bytes(roms.adfs), dfs: bytes(roms.dfs), mrbOS: bytes(roms.mrbOS),
                                  soundExpansion: bytes(roms.soundExpansion), tubeClient: bytes(roms.tubeClient)),
            memory: memory, plus1: plus1, cartridges: cartridges.map(\.cartridge), plus3: plus3,
            joystickInterface: joystickInterface)
        c.printerInterface = printerInterface
        c.romBox = romBox.map { socket in
            var s = ROMBox.Socket(ramAt: socket.page)
            s.name = socket.name
            s.image = [UInt8](socket.image)
            s.writable = socket.writable
            return s
        }
        return c
    }
}

extension WireConfiguration.Cartridge {
    init(_ cartridge: Electron.CartridgeKind?) {
        func data(_ bytes: [UInt8]?) -> Data? { bytes.map { Data($0) } }
        switch cartridge {
        case nil: self.init(kind: "none")
        case .rom(let name, let lower, let upper): self.init(kind: "rom", name: name, first: data(lower), second: data(upper))
        case .soundExpansion: self.init(kind: "soundExpansion")
        case .batteryBackedRAM(let contents): self.init(kind: "batteryBackedRAM", first: data(contents))
        case .quarterMegRAM: self.init(kind: "quarterMegRAM")
        case .tube(let hostROM): self.init(kind: "tube", first: data(hostROM))
        case .disc(let model, let rom): self.init(kind: "disc", model: model, first: data(rom))
        case .megaGames(let image): self.init(kind: "megaGames", first: data(image))
        case .stopPress64(let rom): self.init(kind: "stopPress64", first: data(rom))
        case .click(let rom, let ram): self.init(kind: "click", first: data(rom), second: data(ram))
        case .elkSD(let rom): self.init(kind: "elkSD", first: data(rom))
        }
    }

    var cartridge: Electron.CartridgeKind? {
        let one = first.map { [UInt8]($0) }, two = second.map { [UInt8]($0) }
        return switch kind {
        case "none": nil
        case "rom": .rom(name: name ?? "", lower: one, upper: two)
        case "soundExpansion": .soundExpansion
        case "batteryBackedRAM": .batteryBackedRAM(contents: one)
        case "quarterMegRAM": .quarterMegRAM
        case "tube": .tube(hostROM: one)
        case "disc": .disc(model ?? .ap34, rom: one ?? [])
        case "megaGames": .megaGames(image: one ?? [])
        case "stopPress64": .stopPress64(rom: one ?? [])
        case "click": .click(rom: one ?? [], ram: two)
        case "elkSD": .elkSD(rom: one ?? [])
        default: preconditionFailure("the core gave a cartridge of an unknown kind, \(kind)")
        }
    }
}
