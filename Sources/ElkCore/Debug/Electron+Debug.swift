// The machine's side of the debugger: registers by name, the stack, and
// the hardware's state as labelled rows.

extension Electron {
    /// The debugger, created on first use.
    public var debugger: Debugger {
        if let existing = debuggerIfCreated {
            return existing
        }
        let created = Debugger(machine: self)
        debuggerIfCreated = created
        return created
    }

    /// Whether the debugger has stopped the machine (`run` does nothing
    /// until it's resumed).
    public var isStoppedByDebugger: Bool {
        debuggerIfCreated?.stopReason != nil
    }

    /// The address of the instruction the CPU is about to execute or is in
    /// the middle of.
    public var instructionAddress: UInt16 {
        cpu.isAboutToExecute ? cpu.abus : cpu.opcodePC
    }

    /// Whether the CPU is between instructions (it is at every stop but a
    /// watchpoint's).
    public var isAtInstruction: Bool { cpu.isAboutToExecute }

    /// A register or flag by name (A X Y S P PC, C Z I D V N), or CYCLES.
    public func register(_ name: String) -> Int? {
        switch name.uppercased() {
        case "A": Int(cpu.a)
        case "X": Int(cpu.x)
        case "Y": Int(cpu.y)
        case "S", "SP": Int(cpu.s)
        case "P": Int(cpu.p)
        case "PC": Int(instructionAddress)
        case "C": cpu.c ? 1 : 0
        case "Z": cpu.z ? 1 : 0
        case "I": cpu.i ? 1 : 0
        case "D": cpu.d ? 1 : 0
        case "V": cpu.v ? 1 : 0
        case "N": cpu.n ? 1 : 0
        case "CYCLES": Int(truncatingIfNeeded: cycles)
        default: nil
        }
    }

    public struct RegisterError: Error, CustomStringConvertible {
        public var description: String
    }

    /// Sets a register or flag by name. PC can only be set between
    /// instructions.
    public func setRegister(_ name: String, to value: Int) throws(RegisterError) {
        let byte = UInt8(truncatingIfNeeded: value)
        let flag = value != 0
        switch name.uppercased() {
        case "A": cpu.a = byte
        case "X": cpu.x = byte
        case "Y": cpu.y = byte
        case "S", "SP": cpu.s = byte
        case "P": cpu.p = byte
        case "PC":
            guard cpu.isAboutToExecute else {
                throw RegisterError(description: "PC can only be changed between instructions: step first")
            }
            cpu.jump(to: UInt16(truncatingIfNeeded: value))
        case "C": cpu.c = flag
        case "Z": cpu.z = flag
        case "I": cpu.i = flag
        case "D": cpu.d = flag
        case "V": cpu.v = flag
        case "N": cpu.n = flag
        default: throw RegisterError(description: "no register \(name)")
        }
        rewinder?.keyframe()
    }

    /// What's on the stack, top first: from S+1 up to &1FF.
    public var stackContents: [(address: UInt16, value: UInt8)] {
        let s = Int(cpu.s)
        guard s < 0xFF else { return [] }
        return (s + 1...0xFF).prefix(48).map { offset in
            let address = UInt16(0x100 + offset)
            return (address, peek(address))
        }
    }
}

// MARK: Hardware state

/// A device's state as labelled rows, for the debugger.
public struct HardwareSection: Sendable, Equatable, Identifiable {
    public struct Row: Sendable, Equatable, Identifiable {
        public var label: String
        public var value: String
        public var id: String { label }
    }

    public var name: String
    public var rows: [Row]
    public var id: String { name }

    init(_ name: String, _ rows: [(String, String)]) {
        self.name = name
        self.rows = rows.map { Row(label: $0.0, value: $0.1) }
    }
}

private func hex(_ value: some BinaryInteger, _ digits: Int = 2) -> String {
    "&" + hexDigits(UInt16(truncatingIfNeeded: value), digits)
}

/// E.g. "12.3".
private func tenths(_ value: Double) -> String {
    let t = Int((value * 10).rounded())
    return "\(t / 10).\(t % 10)"
}

private func bits(_ value: UInt8) -> String {
    (0..<8).reversed().map { value & 1 << $0 != 0 ? "1" : "0" }.joined()
}

extension Electron {
    /// Every device's state.
    public var hardwareState: [HardwareSection] {
        var sections = [ulaState, ulaSoundAndTapeState, memoryState]
        if let plus1 { sections.append(plus1State(plus1)) }
        if let plus3 { sections.append(plus3State(plus3)) }
        if let romBox {
            sections.append(HardwareSection("ROMBox", romBox.sockets.map { socket in
                ("Page \(socket.page)", socket.writable ? "RAM" : socket.name)
            }))
        }
        return sections
    }

    /// What's in a paged ROM page.
    public func romPageName(_ page: UInt8) -> String {
        switch page {
        case 8, 9: return "keyboard"
        case 10, 11: return "BASIC"
        default:
            if let plus3, plus3.roms.contains(where: { $0.page == page }) {
                return page == 4 ? "ADFS (Plus 3)" : "DFS (Plus 3)"
            }
            if let socket = romBox?.sockets.first(where: { $0.page == page }) {
                return socket.writable ? "sideways RAM (ROMBox)" : "\(socket.name) (ROMBox)"
            }
            if let plus1 {
                switch page {
                case 12: return "Expansion ROM (Plus 1)"
                case 0, 1: return plus1.slots[1].map { "\($0.name) (rear slot)" } ?? "rear slot (empty)"
                case 2, 3: return plus1.slots[0].map { "\($0.name) (front slot)" } ?? "front slot (empty)"
                case 13: return "cartridges' page 13"
                default: break
                }
            }
            return "nothing"
        }
    }

    var ulaState: HardwareSection {
        let names = ["", "", "display end", "RTC", "receive full", "transmit empty", "high tone"]
        func interrupts(_ value: UInt8) -> String {
            let set = (2..<7).filter { value & 1 << $0 != 0 }.map { names[$0] }
            return set.isEmpty ? "none" : set.joined(separator: ", ")
        }
        let modes = ["640×256, 2 colours", "320×256, 4 colours", "160×256, 16 colours", "80 column text, 2 colours",
                     "320×256, 2 colours", "160×256, 4 colours", "40 column text, 2 colours", "320×256, 2 colours"]
        let mode = Int(ula.screenMode & 7)
        let palette = (0..<8).map { hexDigits(UInt16(~ula.palette[$0]), 2) }.joined(separator: " ")
        return HardwareSection("ULA", [
            ("Screen mode", "\(mode) (\(modes[mode]))"),
            ("Screen start", hex(ula.screenStart, 4)),
            ("Beam", "line \(ula.line), cycle \(ula.h)"),
            ("Next screen byte", hex(ula.screenAddress & 0x7FFF, 4)),
            ("Interrupt status", "\(hex(ula.statusRegister)) %\(bits(ula.statusRegister))"),
            ("Pending", interrupts(ula.status)),
            ("Enabled", "\(hex(ula.enable)) \(interrupts(ula.enable))"),
            ("IRQ", ula.irq ? "asserted" : "—"),
            ("Power-on reset flag", ula.powerOnReset ? "set" : "clear"),
            ("ROM page", "\(ula.romPage) (\(romPageName(ula.romPage)))"),
            ("Palette (&FE08-&FE0F)", palette),
            ("Fields", "\(ula.fieldCount)"),
        ])
    }

    var ulaSoundAndTapeState: HardwareSection {
        let comms = switch ula.commsMode {
        case .cassetteIn: "cassette input"
        case .sound: "sound"
        case .cassetteOut: "cassette output"
        case .unused: "unused (3)"
        }
        let tone = 1_000_000 / (32 * (Int(ula.counter) + 1))
        return HardwareSection("ULA sound and cassette", [
            ("Mode (&FE07 b1-2)", comms),
            ("Counter (&FE06)", "\(hex(ula.counter)) (\(tone)Hz tone)\(ula.commsMode == .sound ? ", sounding" : "")"),
            ("Cassette motor", ula.motorOn ? "on" : "off"),
            ("Caps lock light", ula.capsLockLight ? "on" : "off"),
            ("Data (&FE04)", hex(ula.dataShift)),
            ("Tape", tape.map { "\(tenths($0.elapsed))s of \(tenths($0.duration))s" } ?? "none"),
        ])
    }

    var memoryState: HardwareSection {
        var rows: [(String, String)] = [
            ("Upgrade", upgradeName),
        ]
        if configuration.memory != .none {
            rows.append(("Fast RAM", "below \(hex(fastBelow, 4))" + (shadowing ? ", and shadowing the screen" : "")))
        }
        if configuration.memory.usesMasterRAMBoard {
            rows.append(("Master RAM Board", mrbMapped ? "switched in" : "switched out (&FC7F b7)"))
        }
        return HardwareSection("Memory", rows)
    }

    var upgradeName: String {
        switch configuration.memory {
        case .none: "none"
        case .turbo: "Turbo board"
        case .masterRAMBoardTurbo: "Master RAM Board (Turbo mode)"
        case .masterRAMBoardShadow: "Master RAM Board (64K mode)"
        }
    }

    func plus1State(_ plus1: Plus1) -> HardwareSection {
        HardwareSection("Plus 1", [
            ("Front slot (pages 2, 3)", plus1.slots[0]?.name ?? "empty"),
            ("Rear slot (pages 0, 1)", plus1.slots[1]?.name ?? "empty"),
            ("ADC result (&FC70)", "\(hex(plus1.adcResult))\(plus1.adcDone ? "" : ", converting")"),
            ("Analogue inputs", (0..<4).map { "\(plus1.analogue[$0])" }.joined(separator: " ")),
            ("Fire buttons", "\(plus1.fire.0 ? "1" : "0") \(plus1.fire.1 ? "1" : "0")"),
        ])
    }

    func plus3State(_ plus3: Plus3) -> HardwareSection {
        let fdc = plus3.fdc
        var rows: [(String, String)] = [
            ("Status", "\(hex(fdc.peek(0))) %\(bits(fdc.peek(0)))"),
            ("Track / sector / data", "\(fdc.peek(1)) / \(fdc.peek(2)) / \(hex(fdc.peek(3)))"),
            ("INTRQ / DRQ (NMI)", "\(fdc.intrq ? "1" : "0") / \(fdc.drq ? "1" : "0")"),
            ("Selected", fdc.selectedDrive.map {
                "drive \($0), \(fdc.isSideUpper ? "upper" : "lower") side, \(fdc.isDoubleDensity ? "double" : "single") density"
            } ?? "no drive"),
        ]
        for drive in plus3.drives {
            rows.append(("Drive \(drive.id)", "\(drive.disc == nil ? "empty" : "disc in"), track \(drive.track), motor \(drive.spinning ? "on" : "off")"))
        }
        return HardwareSection("Plus 3 (WD1770)", rows)
    }
}
