// The Electron's ULA: video, the interrupts, the ROM paging register, sound
// and the cassette interface. (The keyboard and the CPU's clock are the
// machine's: see Electron.swift.)
//
// Cycle by cycle at 2MHz, after David Banks's FPGA recreation of the ULA,
// ElectronULA.vhd (hoglet67/ElectronFpga), whose timings were measured
// against real machines:
//
// - A line is 128 cycles (1024 pixels at 16MHz): pixels in cycles 0-79,
//   hsync in 96-103. A field is 312 lines; pixels on lines 0-255 (0-249 in
//   the text modes 3 and 6, whose character rows are 10 lines with the last
//   two blank), vsync from the start of line 281 to the middle of 283.
// - The display end interrupt comes with hsync on the last line of pixels
//   (255, or 249 in the text modes), the real time clock interrupt at the
//   start of line 99.
// - In the 80 column modes (0-3) the ULA reads a byte of screen memory every
//   cycle while it's drawing pixels, and the CPU can't have the RAM then
//   (see `contending`). Blank lines in modes 3 and 6 aren't contended.
// - The screen address counts up from the start address (&FE02/&FE03) and
//   wraps from &7FFF to the bottom of the mode's screen memory.
//
// Registers (SHEILA, &FE00-&FE0F, mirrored through &FExx):
//
//     &FE00 R: interrupt status (b7 1, b6-2 the sources, b1 power on, b0 any)
//           W: interrupt enable (b6-2)
//     &FE02/3 W: screen start (&FE02 b7-5 -> address b8-6, &FE03 b5-0 -> b14-9)
//     &FE04 R: cassette data (clears receive full) W: cassette data (clears
//           transmit empty)
//     &FE05 W: b6-4 clear high tone, RTC, display end; b3-0 the paged ROM
//     &FE06 W: sound/cassette counter
//     &FE07 W: b7 caps lock LED, b6 cassette motor, b5-3 screen mode, b2-1
//           comms mode (0 cassette in, 1 sound, 2 cassette out)
//     &FE08-&FE0F W: palette (a 1 bit turns a colour component off)

public struct ElectronULA: Codable, Sendable {
    public enum Interrupt {
        public static let powerOnReset: UInt8 = 0x02
        public static let displayEnd: UInt8 = 0x04
        public static let rtc: UInt8 = 0x08
        public static let receiveFull: UInt8 = 0x10
        public static let transmitEmpty: UInt8 = 0x20
        public static let highTone: UInt8 = 0x40
    }

    public enum CommsMode: UInt8, Codable, Sendable {
        case cassetteIn = 0
        case sound = 1
        case cassetteOut = 2
        case unused = 3
    }

    // MARK: Timing constants

    public static let cyclesPerLine = 128
    public static let linesPerField = 312
    public static let cyclesPerField = cyclesPerLine * linesPerField
    static let activeCycles = 80
    static let hsyncStart = 96
    static let hsyncEnd = 104
    static let tvHsyncDelay = 2
    static let vsyncStartLine = 281
    static let vsyncEndLine = 283
    static let rtcLine = 99

    // MARK: Registers

    /// Interrupt sources (bits 2-6) that are pending.
    public internal(set) var status: UInt8 = 0
    public internal(set) var enable: UInt8 = 0
    public internal(set) var powerOnReset = true
    /// Screen start address (bits 6-14).
    public internal(set) var screenStart: UInt16 = 0
    public internal(set) var dataShift: UInt8 = 0
    /// &FE05 bits 0-3. Pages 8-11 are the ULA's own (8 and 9 the keyboard,
    /// 10 and 11 BASIC); once one is selected only 8-15 can be selected
    /// until 12-15 is.
    public internal(set) var romPage: UInt8 = 0
    public internal(set) var counter: UInt8 = 0
    public internal(set) var commsMode = CommsMode.sound
    public internal(set) var motorOn = false
    public internal(set) var capsLockLight = false
    public internal(set) var screenMode: UInt8 = 0
    /// The palette registers (&FE08-&FE0F) inverted, so a 1 is a colour on.
    var palette = InlineArray<8, UInt8>(repeating: 0)
    /// What each 4-bit pixel value shows: 0x0RGB, each component 0 or F.
    var colours = InlineArray<16, UInt16>(repeating: 0)

    // MARK: Video state

    public internal(set) var h = 0
    public internal(set) var line = 0
    var charRow = 0
    var lastLine = false
    /// Address bits 6-14 of the start of the character row.
    var rowAddress = 0
    /// Address bits 3-14 of the next byte.
    var byteAddress = 0
    /// The byte being shown (a 40 column mode shows each for two cycles).
    var shown: UInt8 = 0
    /// Frames finished, for the machine to notice a new one.
    public internal(set) var fieldCount = 0

    // Mode properties, refreshed by `setMode`.
    var bitsPerPixel = 1
    var fortyColumns = false
    var textMode = false
    /// Address bits 11-14 a wrapped address takes.
    var modeBase = 0x6

    // MARK: Sound and cassette

    var soundCounter = 0
    public internal(set) var soundBit = false

    // Receive (the tone decoder: see `tapePulse`).
    var inData = false
    var inTone = false
    var inBits = 0
    var ignoreNext = false
    /// Low tone slots since the last pulse (two make a 1200Hz cycle).
    var lowSlots = 0

    // Transmit: a 1200 baud bit clock, running whatever the comms mode.
    var outBits = 0
    var outClock = 0
    /// Bytes read from tape so far (received, then read by the CPU): how
    /// tools tell a loader's still loading.
    public internal(set) var tapeBytesRead = 0
    /// Bytes written to tape (in cassette out mode), for saving.
    public var transmitted: [UInt8] = []
    public var recordsTransmitted = false

    public init() {
        setMode(0)
        updateColours()
    }

    // MARK: Interrupts

    /// The ULA's IRQ output.
    public var irq: Bool { status & enable & 0x7C != 0 }

    public var statusRegister: UInt8 {
        0x80 | (status & 0x7C) | (powerOnReset ? Interrupt.powerOnReset : 0) | (irq ? 1 : 0)
    }

    // MARK: Registers

    /// A read of &FExx. `peek` leaves side effects alone.
    public mutating func read(_ address: UInt16, peek: Bool = false) -> UInt8 {
        switch address & 0x0F {
        case 0x00:
            let value = statusRegister
            if !peek { powerOnReset = false }
            return value
        case 0x04:
            if !peek {
                if status & Interrupt.receiveFull != 0 && commsMode == .cassetteIn { tapeBytesRead &+= 1 }
                status &= ~Interrupt.receiveFull
            }
            return dataShift
        default:
            // The Issue 6 ULA's open bus (the Issue 4's gives the OS ROM).
            return 0xFE
        }
    }

    public mutating func write(_ address: UInt16, _ value: UInt8) {
        switch address & 0x0F {
        case 0x00:
            enable = value & 0x7C
        case 0x02:
            screenStart = (screenStart & 0x7E00) | UInt16(value & 0xE0) << 1
        case 0x03:
            screenStart = (screenStart & 0x01C0) | UInt16(value & 0x3F) << 9
        case 0x04:
            dataShift = value
            status &= ~Interrupt.transmitEmpty
            if recordsTransmitted && commsMode == .cassetteOut {
                transmitted.append(value)
            }
        case 0x05:
            if value & 0x40 != 0 { status &= ~Interrupt.highTone }
            if value & 0x20 != 0 { status &= ~Interrupt.rtc }
            if value & 0x10 != 0 { status &= ~Interrupt.displayEnd }
            if romPage & 0x0C == 0x08 {
                // The ULA's own pages: only 8-15 are honoured.
                if value & 0x08 != 0 { romPage = value & 0x0F }
            } else {
                romPage = value & 0x0F
            }
        case 0x06:
            counter = value
        case 0x07:
            capsLockLight = value & 0x80 != 0
            motorOn = value & 0x40 != 0
            setMode(Int(value >> 3 & 7))
            let mode = CommsMode(rawValue: value >> 1 & 3)!
            if mode != commsMode {
                commsMode = mode
                soundCounter = 0
                resetReceiver()
            }
            // Entering cassette out raises receive full, a quirk games
            // (Southern Belle) depend on.
            if mode == .cassetteOut { status |= Interrupt.receiveFull }
            if !motorOn { resetReceiver() }
        default:
            palette[Int(address & 7)] = ~value
            updateColours()
        }
    }

    mutating func setMode(_ mode: Int) {
        screenMode = UInt8(mode)
        switch mode {
        case 0: (bitsPerPixel, fortyColumns, textMode, modeBase) = (1, false, false, 0x6)
        case 1: (bitsPerPixel, fortyColumns, textMode, modeBase) = (2, false, false, 0x6)
        case 2: (bitsPerPixel, fortyColumns, textMode, modeBase) = (4, false, false, 0x6)
        case 3: (bitsPerPixel, fortyColumns, textMode, modeBase) = (1, false, true, 0x8)
        case 5: (bitsPerPixel, fortyColumns, textMode, modeBase) = (2, true, false, 0xB)
        case 6: (bitsPerPixel, fortyColumns, textMode, modeBase) = (1, true, true, 0xC)
        default: (bitsPerPixel, fortyColumns, textMode, modeBase) = (1, true, false, 0xB) // 4, and 7 is 4
        }
    }

    /// Which palette bits give each pixel value's red, green and blue
    /// (register index * 8 + bit), from ElectronULA.vhd.
    static let colourBits: [(r: Int, g: Int, b: Int)] = [
        (1 * 8 + 0, 1 * 8 + 4, 0 * 8 + 4), (7 * 8 + 0, 7 * 8 + 4, 6 * 8 + 4),
        (1 * 8 + 1, 1 * 8 + 5, 0 * 8 + 5), (7 * 8 + 1, 7 * 8 + 5, 6 * 8 + 5),
        (3 * 8 + 0, 3 * 8 + 4, 2 * 8 + 4), (5 * 8 + 0, 5 * 8 + 4, 4 * 8 + 4),
        (3 * 8 + 1, 3 * 8 + 5, 2 * 8 + 5), (5 * 8 + 1, 5 * 8 + 5, 4 * 8 + 5),
        (1 * 8 + 2, 0 * 8 + 2, 0 * 8 + 6), (7 * 8 + 2, 6 * 8 + 2, 6 * 8 + 6),
        (1 * 8 + 3, 0 * 8 + 3, 0 * 8 + 7), (7 * 8 + 3, 6 * 8 + 3, 6 * 8 + 7),
        (3 * 8 + 2, 2 * 8 + 2, 2 * 8 + 6), (5 * 8 + 2, 4 * 8 + 2, 4 * 8 + 6),
        (3 * 8 + 3, 2 * 8 + 3, 2 * 8 + 7), (5 * 8 + 3, 4 * 8 + 3, 4 * 8 + 7),
    ]

    mutating func updateColours() {
        for i in 0..<16 {
            let bits = Self.colourBits[i]
            func on(_ bit: Int) -> Bool { palette[bit >> 3] >> (bit & 7) & 1 != 0 }
            colours[i] = (on(bits.r) ? 0xF00 : 0) | (on(bits.g) ? 0x0F0 : 0) | (on(bits.b) ? 0x00F : 0)
        }
    }

    /// The colour a pixel value shows, 0x0RGB.
    public func colour(_ value: Int) -> UInt16 { colours[value & 15] }

    // MARK: Video

    /// Whether this line has pixels (and the ULA reads screen memory).
    @inline(__always)
    var lineHasPixels: Bool {
        line < (textMode ? 250 : 256) && charRow < 8
    }

    /// True while the ULA has the RAM to itself: drawing pixels in an 80
    /// column mode. A CPU access to RAM waits.
    @inline(__always)
    public var contending: Bool {
        !fortyColumns && h < Self.activeCycles && lineHasPixels
    }

    /// The address of the next screen byte.
    @inline(__always)
    public var screenAddress: Int { byteAddress << 3 | (charRow & 7) }

    @inline(__always)
    mutating func wrapByteAddress() {
        byteAddress &= 0xFFF
        if byteAddress >> 8 == 0 {
            byteAddress = modeBase << 8 | (byteAddress & 0xFF)
        }
    }

    /// Runs one 2MHz cycle of video, writing its 8 pixels into `unit`.
    /// Returns the interrupts raised.
    @inline(__always)
    public mutating func tickVideo(ram: UnsafePointer<UInt8>, unit: inout VideoUnit) {
        var flags: UInt16 = 0

        if h < Self.activeCycles {
            if lineHasPixels {
                if !fortyColumns || h & 1 == 0 {
                    shown = ram[screenAddress & 0x7FFF]
                }
                emitPixels(&unit, half: fortyColumns ? h & 1 : 0)
            } else {
                unit.pixels = .zero
            }
            // The address counts across every line, pixels or not: the
            // blank last line of a text mode's row takes it to the next row.
            if !fortyColumns || h & 1 != 0 {
                byteAddress += 1
                wrapByteAddress()
            }
        } else {
            unit.pixels = .zero
        }

        // The TV sees hsync 2 cycles late: where the BBC Micro's CRTC puts
        // it, for which TVOutput's window is set, so the picture's centred
        // as on a television (whose line timing centres the Electron's).
        if h >= Self.hsyncStart + Self.tvHsyncDelay && h < Self.hsyncEnd + Self.tvHsyncDelay {
            flags |= VideoUnit.hsyncFlag
        }
        if h >= Self.hsyncStart && h < Self.hsyncEnd {
            if h == Self.hsyncStart && line == (textMode ? 249 : 255) {
                status |= Interrupt.displayEnd
            }
            // At the start of hsync the next row starts where this one
            // ended (after its last line), or the line goes back to the
            // start of the row.
            if lastLine {
                rowAddress = byteAddress >> 3
            } else {
                byteAddress = rowAddress << 3
                wrapByteAddress()
            }
        }
        if (line == Self.vsyncStartLine) || (line == Self.vsyncStartLine + 1)
            || (line == Self.vsyncEndLine && h < Self.cyclesPerLine / 2) {
            flags |= VideoUnit.vsyncFlag
        }
        unit.pixels[1] = (unit.pixels[1] & 0x0FFF) | flags << 12

        if h == 0 && line == Self.rtcLine {
            status |= Interrupt.rtc
        }

        // The character row moves on at the end of hsync.
        if h == Self.hsyncEnd {
            if line == Self.linesPerField - 1 || lastLine {
                charRow = 0
            } else {
                charRow += 1
            }
            lastLine = charRow == (textMode ? 9 : 7)
        }
        if !textMode {
            // VA3 is held at 0 in a graphics mode (Vertical Rupture needs it).
            charRow &= 7
            lastLine = charRow == 7
        }

        h += 1
        if h == Self.cyclesPerLine {
            h = 0
            line += 1
            if line == Self.linesPerField {
                line = 0
                fieldCount &+= 1
                rowAddress = Int(screenStart >> 6)
                byteAddress = Int(screenStart >> 3)
                wrapByteAddress()
            }
        }
    }

    @inline(__always)
    mutating func emitPixels(_ unit: inout VideoUnit, half: Int) {
        let d = Int(shown)
        // Pixels per byte: 8, 4 or 2; each 16MHz pixel shows the byte's
        // pixel at index (position >> shift).
        let shift = (bitsPerPixel == 1 ? 0 : bitsPerPixel == 2 ? 1 : 2) + (fortyColumns ? 1 : 0)
        let base = half * 8
        for k in 0..<8 {
            let i = (base + k) >> shift
            let value: Int
            switch bitsPerPixel {
            case 1:
                value = (d >> (7 - i) & 1) << 3
            case 2:
                value = (d >> (7 - i) & 1) << 3 | (d >> (3 - i) & 1) << 1
            default:
                value = (d >> (7 - i) & 1) << 3 | (d >> (5 - i) & 1) << 2 | (d >> (3 - i) & 1) << 1 | (d >> (1 - i) & 1)
            }
            unit.pixels[k] = colours[value]
        }
    }

    // MARK: Sound

    /// Runs one 2MHz cycle of the sound counter and the cassette's bit
    /// clock.
    @inline(__always)
    public mutating func tickSound() {
        if commsMode == .sound {
            if soundCounter <= 0 {
                // A tone of 1MHz / (32 * (S + 1)).
                soundCounter = 32 * (Int(counter) + 1)
                soundBit.toggle()
            }
            soundCounter -= 1
        }

        // The transmitter's 1200 baud clock: 2MHz / 1200 is 5000 / 3.
        outClock += 3
        if outClock >= 5000 {
            outClock -= 5000
            if outBits == 0 {
                if status & Interrupt.transmitEmpty == 0 { outBits = 9 }
            } else {
                if outBits == 1 { status |= Interrupt.transmitEmpty }
                outBits -= 1
            }
        }
    }

    /// The speaker: high or low.
    @inline(__always)
    public var soundLevel: Float { commsMode == .sound && soundBit ? 1 : 0 }

    // MARK: Cassette

    mutating func resetReceiver() {
        inData = false
        inTone = false
        inBits = 0
        ignoreNext = false
        lowSlots = 0
    }

    /// A slot of tape went past the head (see Tape): one cycle of 2400Hz,
    /// half of 1200Hz, or nothing.
    public mutating func tapeSlot(_ signal: Tape.Signal) {
        guard commsMode == .cassetteIn && motorOn else { return }
        switch signal {
        case .high:
            lowSlots = 0
            tapePulse(long: false)
        case .low:
            lowSlots += 1
            if lowSlots == 2 {
                lowSlots = 0
                tapePulse(long: true)
            }
        case .silence:
            lowSlots = 0
        }
    }

    /// One cycle of tone: a short one (2400Hz) or a long one (1200Hz). The
    /// ULA's tone decoder, as ElectronULA.vhd has it: high tone, then a
    /// start bit (one long), eight data bits (a long, or two shorts),
    /// then the stop bit, and either another start bit or more tone.
    mutating func tapePulse(long: Bool) {
        if !inData && !inTone && !long {
            inTone = true
            inBits = 0
            status |= Interrupt.highTone
        } else if !inData && inTone && long {
            // Start bit.
            inData = true
            inTone = false
            inBits = 0
        } else if inData && ignoreNext {
            // The second short of a 1.
            ignoreNext = false
        } else if inData && inBits < 9 {
            if inBits < 8 {
                dataShift = (long ? 0 : 0x80) | dataShift >> 1
                if inBits == 7 { status |= Interrupt.receiveFull }
            }
            ignoreNext = !long
            inBits += 1
        } else if inData && inBits == 9 {
            if long {
                inData = true
                inTone = false
                inBits = 0
            } else {
                inData = false
                inTone = true
                inBits = 0
                status |= Interrupt.highTone
            }
        }
    }

    // MARK: Reset

    /// BREAK resets the CPU, not the ULA. Power on clears everything.
    public mutating func powerOn() {
        self = ElectronULA()
    }
}
