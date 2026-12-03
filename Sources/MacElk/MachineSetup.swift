import ElkCore
import ElkROMs
import Foundation

/// The hardware the user has chosen, as it's saved: what's fitted, and ROM
/// cartridges by file (so the defaults don't hold ROM images).
struct MachineSetup: Codable, Equatable, Sendable {
    /// What's in a Plus 1 slot.
    enum Cartridge: Codable, Equatable, Hashable, Sendable {
        case soundExpansion
        /// A ROM cartridge image (8K, 16K, or 32K for both halves).
        case rom(path: String)
        /// ACP's Advanced Battery-backed RAM: what it holds is kept in
        /// Application Support, by slot.
        case batteryBackedRAM
        /// ACP's Advanced Quarter Meg RAM.
        case quarterMegRAM
        /// Acorn's Tube interface with a 6502 Second Processor, and the
        /// Electron Tube host ROM.
        case tube(hostROMPath: String)
        /// A disc interface cartridge and its DFS ROM.
        case disc(DiscCartridge.Model, romPath: String)
        /// The Mega Games Cartridge and its flash image.
        case megaGames(path: String)
        /// Slogger's Stop Press 64 and its ROMs.
        case stopPress64(path: String)
        /// Slogger's Click and its ROM: its RAM is kept in Application
        /// Support, by slot.
        case click(romPath: String)
        /// RAMTOP Retro's ElkSD-Plus 1: its MMFS ROM and the SD card image.
        case elkSD(romPath: String, cardPath: String)

        /// A disc interface, which brings its own drives.
        static func hasDiscInterface(_ setup: MachineSetup) -> Bool {
            setup.plus1 && setup.cartridges.contains { $0?.isDiscInterface == true }
        }

        /// A disc interface, which brings its own drives.
        var isDiscInterface: Bool {
            if case .disc = self { return true }
            return false
        }

        var name: String {
            switch self {
            case .soundExpansion: "Sound Expansion"
            case .rom(let path): URL(fileURLWithPath: path).deletingPathExtension().lastPathComponent
            case .batteryBackedRAM: "Battery-backed RAM"
            case .quarterMegRAM: "Quarter Meg RAM"
            case .tube: "Tube + 6502 Second Processor"
            case .disc(let model, _): model.displayName
            case .megaGames: "Mega Games Cartridge"
            case .stopPress64: "Stop Press 64"
            case .click: "Click"
            case .elkSD(_, let card): "ElkSD-Plus 1 (\(URL(fileURLWithPath: card).lastPathComponent))"
            }
        }
    }

    /// A ROMBox socket: a ROM image by file, or 16K of RAM.
    struct Socket: Codable, Equatable, Hashable, Sendable {
        var page: UInt8
        /// The ROM image; nil for RAM.
        var path: String?

        var name: String {
            path.map { URL(fileURLWithPath: $0).deletingPathExtension().lastPathComponent } ?? "Sideways RAM"
        }
    }

    var memory: Electron.MemoryUpgrade = .none
    var plus1 = false
    /// Front (SK1) and rear (SK2).
    var cartridges: [Cartridge?] = [nil, nil]
    var plus3: Electron.DiscFilingSystem?
    var joystickInterface: Electron.JoystickInterface?
    var printerInterface: Electron.PrinterInterface?
    var romBox: [Socket] = []

    /// The pages a ROMBox socket can use: 0-7 and 12-15 (the ULA keeps
    /// 8-11).
    static let socketPages: [UInt8] = Array(0...7) + Array(12...15)

    init() {}

    init(from decoder: Decoder) throws {
        // What was saved before a field existed gets its default.
        let c = try decoder.container(keyedBy: CodingKeys.self)
        memory = try c.decodeIfPresent(Electron.MemoryUpgrade.self, forKey: .memory) ?? .none
        plus1 = try c.decodeIfPresent(Bool.self, forKey: .plus1) ?? false
        cartridges = (try? c.decodeIfPresent([Cartridge?].self, forKey: .cartridges)) ?? [nil, nil]
        if cartridges.count != 2 { cartridges = [nil, nil] }
        plus3 = try c.decodeIfPresent(Electron.DiscFilingSystem.self, forKey: .plus3)
        joystickInterface = try? c.decodeIfPresent(Electron.JoystickInterface.self, forKey: .joystickInterface)
        romBox = (try? c.decodeIfPresent([Socket].self, forKey: .romBox)) ?? []
        printerInterface = try? c.decodeIfPresent(Electron.PrinterInterface.self, forKey: .printerInterface)
    }

    static let defaultsKey = "MacElkSetup"

    static var saved: MachineSetup {
        UserDefaults.standard.data(forKey: defaultsKey).flatMap { try? JSONDecoder().decode(MachineSetup.self, from: $0) }
            ?? MachineSetup()
    }

    func save() {
        if let data = try? JSONEncoder().encode(self) {
            UserDefaults.standard.set(data, forKey: Self.defaultsKey)
        }
    }

    /// Where a battery-backed RAM cartridge's contents are kept.
    /// The SD card image an ElkSD cartridge has, if one's fitted.
    var sdCardPath: String? {
        guard plus1 else { return nil }
        for case .elkSD(_, let card)? in cartridges { return card }
        return nil
    }

    static func batteryRAMURL(slot: Int) -> URL {
        let folder = URL.applicationSupportDirectory.appendingPathComponent("MacElk", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // 0 and 1: ACP's Battery-backed RAM's, by slot; 2 and 3: a Click's.
        let where_ = slot % 2 == 0 ? "front" : "rear"
        return folder.appendingPathComponent(slot < 2 ? "battery-backed-ram-\(where_).bin" : "click-ram-\(where_).bin")
    }

    /// The machine's configuration. A cartridge or ROM whose file can't be
    /// read is left out (and named in `missing`).
    func configuration() -> (configuration: Electron.Configuration, missing: [String]) {
        var missing: [String] = []
        func contents(_ path: String) -> [UInt8]? {
            guard let data = FileManager.default.contents(atPath: path) else {
                missing.append(URL(fileURLWithPath: path).lastPathComponent)
                return nil
            }
            return [UInt8](data)
        }
        let kinds: [Electron.CartridgeKind?] = cartridges.enumerated().map { slot, cartridge in
            switch cartridge {
            case nil: return nil
            case .soundExpansion: return .soundExpansion
            case .rom(let path):
                return contents(path).map { .rom(name: cartridge!.name, lower: $0, upper: nil) }
            case .batteryBackedRAM:
                let saved = FileManager.default.contents(atPath: Self.batteryRAMURL(slot: slot).path)
                return .batteryBackedRAM(contents: saved.map { [UInt8]($0) })
            case .quarterMegRAM:
                return .quarterMegRAM
            case .tube(let path):
                return contents(path).map { .tube(hostROM: $0) }
            case .disc(let model, let path):
                return contents(path).map { .disc(model, rom: $0) }
            case .megaGames(let path):
                return contents(path).map { .megaGames(image: $0) }
            case .stopPress64(let path):
                return contents(path).map { .stopPress64(rom: $0) }
            case .elkSD(let path, _):
                return contents(path).map { .elkSD(rom: $0) }
            case .click(let path):
                let saved = FileManager.default.contents(atPath: Self.batteryRAMURL(slot: slot + 2).path)
                return contents(path).map { .click(rom: $0, ram: saved.map { [UInt8]($0) }) }
            }
        }
        let sockets: [ROMBox.Socket] = romBox.compactMap { socket in
            guard let path = socket.path else { return ROMBox.Socket(ramAt: socket.page) }
            return contents(path).map { ROMBox.Socket(page: socket.page, name: socket.name, image: $0) }
        }
        var configuration = Electron.Configuration(roms: ElkROMs.all, memory: memory, plus1: plus1,
                                                   cartridges: kinds, plus3: plus3,
                                                   joystickInterface: joystickInterface, romBox: sockets)
        configuration.printerInterface = printerInterface
        return (configuration, missing)
    }

    /// The window's subtitle: what's fitted, e.g. "Plus 1, Plus 3".
    var expansions: String {
        var parts: [String] = []
        if memory != .none { parts.append(memory.displayName) }
        if plus1 { parts.append("Plus 1") }
        if plus3 != nil { parts.append("Plus 3") }
        if joystickInterface != nil { parts.append("Joystick") }
        if printerInterface != nil { parts.append("Printer") }
        if !romBox.isEmpty { parts.append("ROMBox") }
        return parts.joined(separator: ", ")
    }
}

extension Electron.JoystickInterface {
    var displayName: String {
        switch self {
        case .firstByte: "First Byte"
        }
    }
}

extension Electron.MemoryUpgrade {
    var displayName: String {
        switch self {
        case .none: "None"
        case .turbo: "Turbo Board"
        case .masterRAMBoardTurbo: "Master RAM Board (Turbo)"
        case .masterRAMBoardShadow: "Master RAM Board (Shadow)"
        }
    }

    var detail: String {
        switch self {
        case .none: "The Electron as it came: 32K, shared with the screen."
        case .turbo: "Slogger's or Elektuur's Turbo board: the bottom 8K in fast RAM of its own."
        case .masterRAMBoardTurbo: "Slogger's Master RAM Board, Turbo mode: the bottom 12K fast."
        case .masterRAMBoardShadow: "Slogger's Master RAM Board, 64K mode: 28K for BASIC in every mode, with OS 3.00."
        }
    }
}

extension Electron.DiscFilingSystem {
    var displayName: String {
        switch self {
        case .adfs: "ADFS"
        case .adfsAndDFS: "ADFS and ACP 1770 DFS"
        }
    }
}

extension Electron.PrinterInterface {
    var displayName: String {
        switch self {
        case .firstByte: "First Byte Printer Interface"
        }
    }
}
