// The Acorn Plus 1 (ALA11): two cartridge slots, an analogue port for
// joysticks and a Centronics printer port, with its Expansion ROM in page
// 12. After MAME's electron/plus1.cpp (Nigel Barnes, BSD-3-Clause) and
// Elkulator's adc.c.
//
//     &FC70 W: start a conversion (ADC0844: bits 0-1 the channel, 2-3 the
//              mode; 4 is single ended). R: the result, 8 bits.
//     &FC71 W: a byte to the printer.
//     &FC72 R: status, active low: b7 printer busy, b6 conversion done,
//              b5 fire button 2, b4 fire button 1.
//
// The front slot (SK1) has pages 2 and 3, the rear (SK2) 0 and 1; both
// share page 13.

public final class Plus1: Expansion {
    /// The slots: 0 is the front (SK1), 1 the rear (SK2).
    public private(set) var slots: [Cartridge?] = [nil, nil]
    let rom: [UInt8]

    /// The ADC's inputs, 0-255 (255 is left or up), for channels 1-4: the
    /// first joystick's x and y, then the second's.
    public var analogue = InlineArray<4, UInt8>(repeating: 128)
    /// Fire buttons, held down.
    public var fire = (false, false)
    /// Gets each byte sent to the printer.
    public var onPrinterByte: ((UInt8) -> Void)?

    var adcResult: UInt8 = 0
    /// Microseconds until the conversion finishes.
    var adcTimer = 0
    var adcDone = true
    static let conversionMicroseconds = 40

    public init(rom: [UInt8]) {
        // Expansion 1.00 is 4K, appearing twice in its 8K, and the 8K twice
        // in the page.
        var image = rom
        while image.count < 0x2000 { image += image.isEmpty ? [UInt8](repeating: 0xFF, count: 0x2000) : image }
        self.rom = Array(image.prefix(0x2000))
    }

    public func insert(_ cartridge: Cartridge?, slot: Int) {
        slots[slot] = cartridge
    }

    /// The slot and its line for a paged ROM read, if a slot has it.
    func cartridgeAccess(_ address: UInt16, page: UInt8) -> [(Cartridge, CartridgeAccess)] {
        let offset = Int(address & 0x3FFF)
        switch page {
        case 0, 1:
            return slots[1].map { [($0, CartridgeAccess(.rom(qa: page & 1 != 0), offset: offset))] } ?? []
        case 2, 3:
            return slots[0].map { [($0, CartridgeAccess(.rom(qa: page & 1 != 0), offset: offset))] } ?? []
        case 13:
            return slots.compactMap { $0 }.map { ($0, CartridgeAccess(.page13, offset: offset)) }
        default:
            return []
        }
    }

    func ioAccesses(_ address: UInt16) -> [(Cartridge, CartridgeAccess)] {
        let select: CartridgeAccess.Select = address >> 8 == 0xFC ? .fred : .jim
        return slots.compactMap { $0 }.map { ($0, CartridgeAccess(select, offset: Int(address & 0xFF))) }
    }

    static func and(_ a: UInt8?, _ b: UInt8?) -> UInt8? {
        switch (a, b) {
        case let (a?, b?): a & b
        case let (a?, nil): a
        case let (nil, b): b
        }
    }

    public func read(_ address: UInt16, page: UInt8) -> UInt8? {
        access(address, page: page, peek: false)
    }

    public func peek(_ address: UInt16, page: UInt8) -> UInt8? {
        access(address, page: page, peek: true)
    }

    func access(_ address: UInt16, page: UInt8, peek: Bool) -> UInt8? {
        var data: UInt8?
        if address < 0xC000 {
            if page == 12 {
                return rom[Int(address & 0x1FFF)]
            }
            for (cartridge, access) in cartridgeAccess(address, page: page) {
                data = Self.and(data, peek ? cartridge.peek(access) : cartridge.read(access))
            }
            return data
        }
        for (cartridge, access) in ioAccesses(address) {
            data = Self.and(data, peek ? cartridge.peek(access) : cartridge.read(access))
        }
        switch address {
        case 0xFC70:
            data = Self.and(data, adcResult)
        case 0xFC72:
            var status: UInt8 = 0x0F
            if !adcDone { status |= 0x40 }
            if !fire.0 { status |= 0x10 }
            if !fire.1 { status |= 0x20 }
            data = Self.and(data, status)
        default:
            break
        }
        return data
    }

    public func write(_ address: UInt16, _ value: UInt8, page: UInt8) {
        if address < 0xC000 {
            for (cartridge, access) in cartridgeAccess(address, page: page) {
                cartridge.write(access, value)
            }
            return
        }
        for (cartridge, access) in ioAccesses(address) {
            cartridge.write(access, value)
        }
        switch address {
        case 0xFC70:
            startConversion(value)
        case 0xFC71:
            onPrinterByte?(value)
        default:
            break
        }
    }

    /// The ADC0844: channel in bits 0-1; bits 2-3 0 or 2 are differential
    /// against the paired channel, 1 single ended, 3 against channel 4.
    func startConversion(_ value: UInt8) {
        let channel = Int(value & 3)
        let a = Int(analogue[channel])
        let result: Int
        switch value >> 2 & 3 {
        case 1:
            result = a
        case 3:
            result = a - Int(analogue[3]) + 128
        default:
            result = a - Int(analogue[channel ^ 1]) + 128
        }
        adcResult = UInt8(clamping: result)
        adcDone = false
        adcTimer = Self.conversionMicroseconds
    }

    public func tick() {
        if adcTimer > 0 {
            adcTimer -= 1
            if adcTimer == 0 { adcDone = true }
        }
        for case let cartridge? in slots { cartridge.tick() }
    }

    public var irq: Bool { slots.contains { $0?.irq ?? false } }
    public var nmi: Bool { slots.contains { $0?.nmi ?? false } }

    public func reset(powerOn: Bool) {
        for case let cartridge? in slots { cartridge.reset(powerOn: powerOn) }
    }

    public func soundLevel() -> Float {
        slots.reduce(0) { $0 + ($1?.soundLevel() ?? 0) }
    }

    public struct State: Codable, Sendable {
        var analogue: InlineArray<4, UInt8>
        var fire0: Bool
        var fire1: Bool
        var adcResult: UInt8
        var adcTimer: Int
        var adcDone: Bool
        var slots: [DeviceState]
    }

    public var savedState: DeviceState {
        .plus1(State(analogue: analogue, fire0: fire.0, fire1: fire.1, adcResult: adcResult, adcTimer: adcTimer,
                     adcDone: adcDone, slots: slots.map { $0?.savedState ?? .none }))
    }

    public func restore(_ state: DeviceState) {
        guard case .plus1(let s) = state else { return }
        analogue = s.analogue
        fire = (s.fire0, s.fire1)
        adcResult = s.adcResult
        adcTimer = s.adcTimer
        adcDone = s.adcDone
        for (cartridge, saved) in zip(slots, s.slots) {
            cartridge?.restore(saved)
        }
    }

    /// Sets a joystick's position (x and y from -1, left or down, to 1,
    /// right or up, as a game controller gives them) and fire button. The
    /// ADC reads high for left and up.
    public func setJoystick(_ index: Int, x: Double, y: Double, fire pressed: Bool) {
        func channel(_ value: Double) -> UInt8 {
            UInt8(clamping: Int(((1 + max(-1, min(1, value))) * 127.5).rounded()))
        }
        analogue[index * 2] = channel(-x)
        analogue[index * 2 + 1] = channel(y)
        if index == 0 { fire.0 = pressed } else { fire.1 = pressed }
    }
}
