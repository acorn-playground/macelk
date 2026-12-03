import ElkCore
import ElkHost
import Foundation

/// The machine's hardware: what's fitted, and changing it.
extension AgentTools {
    /// Agents' names for the memory upgrades.
    static let agentMemory: [String: Electron.MemoryUpgrade] = [
        "none": .none, "turbo": .turbo, "mrb_turbo": .masterRAMBoardTurbo, "mrb_shadow": .masterRAMBoardShadow,
    ]

    /// And for the Plus 3's filing systems.
    static let agentPlus3: [String: Electron.DiscFilingSystem?] = ["none": nil, "adfs": .adfs, "adfs_and_dfs": .adfsAndDFS]

    /// The pages a ROMBox socket can use: 0-7 and 12-15 (the ULA keeps
    /// 8-11).
    static let socketPages: [Int] = Array(0...7) + Array(12...15)

    static func memoryDescription(_ memory: Electron.MemoryUpgrade) -> String {
        switch memory {
        case .none: "none (32K, shared with the screen)"
        case .turbo: "turbo (a Turbo board: the bottom 8K in fast RAM of its own)"
        case .masterRAMBoardTurbo: "mrb_turbo (Slogger's Master RAM Board in Turbo mode: the bottom 12K fast)"
        case .masterRAMBoardShadow: "mrb_shadow (Slogger's Master RAM Board in 64K mode, with OS 3.00: shadow screen memory, 28K for BASIC in every mode)"
        }
    }

    /// What's fitted, in a few words (nil for a bare Electron).
    static func hardwareSummary(_ c: Electron.Configuration) -> String? {
        var parts: [String] = []
        if c.memory != .none { parts.append(c.memory == .turbo ? "a Turbo board" : "a Master RAM Board") }
        if c.plus1 {
            let cartridges = c.cartridges.compactMap { $0?.name }
            parts.append("a Plus 1" + (cartridges.isEmpty ? "" : " (\(cartridges.joined(separator: ", ")))"))
        }
        if let plus3 = c.plus3 { parts.append(plus3 == .adfs ? "a Plus 3 (ADFS)" : "a Plus 3 (ADFS and ACP's DFS)") }
        if c.joystickInterface != nil { parts.append("a First Byte joystick interface") }
        if !c.romBox.isEmpty { parts.append("a ROMBox") }
        return parts.isEmpty ? nil : parts.joined(separator: ", ")
    }

    static func hardwareText(_ m: Electron) -> String {
        let c = m.configuration
        var lines = ["machine: Acorn Electron (OS \(c.memory == .masterRAMBoardShadow ? "3.00, the Master RAM Board's" : "1.00"), BASIC 2)"]
        lines.append("memory: \(memoryDescription(c.memory))")
        if c.plus1 {
            lines.append("plus1: fitted (joysticks, printer port, two cartridge slots)")
            lines.append("  front slot (pages 2, 3): \(c.cartridges.first.flatMap { $0?.name } ?? "empty")")
            lines.append("  rear slot (pages 0, 1): \(c.cartridges.dropFirst().first.flatMap { $0?.name } ?? "empty")")
        } else {
            lines.append("plus1: none")
        }
        switch c.plus3 {
        case nil: lines.append("plus3: none")
        case .adfs?: lines.append("plus3: adfs (ADFS 1.00 in page 4)")
        case .adfsAndDFS?: lines.append("plus3: adfs_and_dfs (ADFS 1.00, and ACP's 1770 DFS 2.20 for DFS discs)")
        }
        lines += driveLines(m).map { "  " + $0 }
        lines.append("joystick_interface: \(c.joystickInterface == nil ? "none" : "first_byte (First Byte's, at &FCC0)")")
        if c.romBox.isEmpty {
            lines.append("rombox: none")
        } else {
            lines.append("rombox:")
            lines += c.romBox.map { "  page \($0.page): \($0.writable ? "16K sideways RAM" : $0.name)" }
        }
        lines.append("paged ROMs (page \(m.ula.romPage) selected):")
        for page in 0..<16 {
            let name = m.romPageName(UInt8(page))
            if name != "nothing" {
                lines.append("  \(String(page).padding(toLength: 2, withPad: " ", startingAt: 0)) \(name)")
            }
        }
        return lines.joined(separator: "\n")
    }

    /// A cartridge from an agent's description of one.
    static func cartridge(_ value: String) throws -> Electron.CartridgeKind? {
        switch value.lowercased() {
        case "empty", "none", "": return nil
        case "sound_expansion": return .soundExpansion
        case "battery_backed_ram": return .batteryBackedRAM(contents: nil)
        case "quarter_meg_ram": return .quarterMegRAM
        case "tube": return .tube(hostROM: nil)
        default:
            if value.lowercased().hasPrefix("tube:") {
                return .tube(hostROM: try readFile(String(value.dropFirst(5))).bytes)
            }
            // The cartridges whose ROM or image is the user's: KIND:PATH.
            if let colon = value.firstIndex(of: ":"), colon != value.startIndex {
                let kind = value[..<colon].lowercased()
                let path = String(value[value.index(after: colon)...])
                switch kind {
                case "ap34": return .disc(.ap34, rom: try readFile(path).bytes)
                case "pegasus400": return .disc(.pegasus400, rom: try readFile(path).bytes)
                case "efs": return .disc(.solidiskEFS, rom: try readFile(path).bytes)
                case "mega_games": return .megaGames(image: try readFile(path).bytes)
                case "stop_press": return .stopPress64(rom: try readFile(path).bytes)
                case "click": return .click(rom: try readFile(path).bytes, ram: nil)
                default: break
                }
            }
            let (url, bytes) = try readFile(value)
            guard !bytes.isEmpty && bytes.count <= 0x8000 else {
                throw ToolFailure("\(url.lastPathComponent) is too big for a cartridge (up to 32K)")
            }
            return .rom(name: url.deletingPathExtension().lastPathComponent, lower: bytes, upper: nil)
        }
    }

    static let cartridgeDescription = "empty, sound_expansion (CSS's Sound Expansion), battery_backed_ram (ACP's 32K), quarter_meg_ram (ACP's 256K), tube (Acorn's Tube interface with a 6502 Second Processor; tube:PATH gives the Electron Tube host ROM image), ap34:PATH, pegasus400:PATH or efs:PATH (a disc interface, with two 5.25\" drives, and its DFS ROM), mega_games:PATH (the Mega Games Cartridge's flash image), stop_press:PATH (Stop Press 64's ROMs), click:PATH (Slogger's Click and its ROM), or the path of a ROM cartridge image (8K, 16K or 32K for both pages). A cartridge fits the Plus 1 if it isn't."

    static let hardwareTools: [Tool] = [
        Tool(definition: ToolDefinition(
            name: "get_hardware",
            description: "What's fitted: the memory upgrade, the Plus 1 and its cartridges, the Plus 3 and its drives, a joystick interface, a ROMBox, and what's in each paged ROM page. set_hardware changes it.",
            inputSchema: schema()
        )) { context, _ in
            .text(try context.perform { session in hardwareText(session.machine) })
        },

        Tool(definition: ToolDefinition(
            name: "set_hardware",
            description: "Change the hardware and power cycle (discs and the tape stay in, breakpoints are kept), then run to the BASIC prompt. Give only what changes. In the app this changes the machine in the window, as the Hardware window does.",
            inputSchema: schema(["memory": ["type": "string", "enum": ["none", "turbo", "mrb_turbo", "mrb_shadow"],
                                            "description": "Memory upgrade: none, turbo (a Turbo board), mrb_turbo or mrb_shadow (Slogger's Master RAM Board in Turbo or 64K mode)"] as JSONValue,
                                 "plus1": prop("boolean", "Fit (true) or remove (false) the Plus 1: two cartridge slots, analogue joysticks and a printer port. Removing it removes the cartridges"),
                                 "plus3": ["type": "string", "enum": ["none", "adfs", "adfs_and_dfs"],
                                           "description": "The Plus 3 disc interface: none, adfs (Acorn's ADFS), or adfs_and_dfs (with ACP's 1770 DFS too, for .ssd/.dsd discs)"] as JSONValue,
                                 "joystick_interface": ["type": "string", "enum": ["none", "first_byte"],
                                                        "description": "A digital joystick interface (First Byte's)"] as JSONValue,
                                 "front_cartridge": prop("string", "The Plus 1's front slot (pages 2 and 3): \(cartridgeDescription)"),
                                 "rear_cartridge": prop("string", "The Plus 1's rear slot (pages 0 and 1): as front_cartridge"),
                                 "rombox": ["type": "array",
                                            "items": ["type": "object",
                                                      "properties": ["page": prop("integer", "The socket's page: 0-7 or 12-15"),
                                                                     "path": prop("string", "A ROM image (up to 16K); leave out for 16K of sideways RAM")]],
                                            "description": "The ROMBox's sockets (replacing any there were); [] removes the ROMBox"] as JSONValue])
        )) { context, args in
            var memory: Electron.MemoryUpgrade?
            if let name = args["memory"]?.stringValue {
                guard let named = agentMemory[name] else { throw ToolFailure("memory must be none, turbo, mrb_turbo or mrb_shadow") }
                memory = named
            }
            var plus3: Electron.DiscFilingSystem??
            if let name = args["plus3"]?.stringValue {
                guard let named = agentPlus3[name] else { throw ToolFailure("plus3 must be none, adfs or adfs_and_dfs") }
                plus3 = .some(named)
            }
            var joystick: Electron.JoystickInterface??
            if let name = args["joystick_interface"]?.stringValue {
                switch name {
                case "none": joystick = .some(nil)
                case "first_byte": joystick = .some(.firstByte)
                default: throw ToolFailure("joystick_interface must be none or first_byte")
                }
            }
            var cartridges: [Int: Electron.CartridgeKind?] = [:]
            for (slot, key) in ["front_cartridge", "rear_cartridge"].enumerated() {
                if let value = args[key]?.stringValue {
                    cartridges[slot] = .some(try cartridge(value))
                }
            }
            var romBox: [ROMBox.Socket]?
            if let sockets = args["rombox"]?.arrayValue {
                var pages: Set<Int> = []
                romBox = try sockets.map { socket in
                    guard let page = socket["page"]?.intValue, socketPages.contains(page) else {
                        throw ToolFailure("each ROMBox socket needs a page: 0-7 or 12-15")
                    }
                    guard pages.insert(page).inserted else { throw ToolFailure("two ROMBox sockets at page \(page)") }
                    guard let path = socket["path"]?.stringValue else { return ROMBox.Socket(ramAt: UInt8(page)) }
                    let (url, bytes) = try readFile(path)
                    guard bytes.count <= 0x4000 else { throw ToolFailure("\(url.lastPathComponent) is bigger than 16K") }
                    return ROMBox.Socket(page: UInt8(page), name: url.deletingPathExtension().lastPathComponent, image: bytes)
                }
            }
            let plus1 = args["plus1"]?.boolValue
            guard memory != nil || plus3 != nil || joystick != nil || !cartridges.isEmpty || romBox != nil || plus1 != nil else {
                throw ToolFailure("nothing to change: give memory, plus1, plus3, joystick_interface, front_cartridge, rear_cartridge or rombox")
            }
            let newCartridges = cartridges, newROMBox = romBox, newMemory = memory, newPlus3 = plus3, newJoystick = joystick
            return .text(try context.perform { session in
                var c = session.machine.configuration
                if let newMemory { c.memory = newMemory }
                if let newPlus3 { c.plus3 = newPlus3 }
                if let newJoystick { c.joystickInterface = newJoystick }
                if let newROMBox { c.romBox = newROMBox }
                if c.cartridges.count < 2 { c.cartridges += [Electron.CartridgeKind?](repeating: nil, count: 2 - c.cartridges.count) }
                for (slot, kind) in newCartridges {
                    c.cartridges[slot] = kind
                    if kind != nil { c.plus1 = true }
                }
                if let plus1 {
                    if !plus1 && newCartridges.values.contains(where: { $0 != nil }) {
                        throw ToolFailure("cartridges need the Plus 1")
                    }
                    c.plus1 = plus1
                    if !plus1 { c.cartridges = [nil, nil] }
                }
                session.powerCycle(configuration: c)
                runUntilIdle(session, maxSeconds: 10)
                return hardwareText(session.machine) + "\n" + summary(session)
            })
        },
    ]
}
