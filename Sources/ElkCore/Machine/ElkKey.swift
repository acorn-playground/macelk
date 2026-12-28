import CElk

/// A key on the Electron's keyboard: its place in the matrix, bit << 4 |
/// column. The CPU reads the keyboard in paged ROM pages 8 and 9: each of
/// address lines A0-A13 held low selects a column, and the data bus's low
/// four bits are the keys down in the columns selected.
///
///     column  bit 0   bit 1   bit 2   bit 3
///        0    →       COPY            SPACE
///        1    ←       ↓       RETURN  DELETE
///        2    -       ↑       :
///        3    0       P       ;       /
///        4    9       O       L       .
///        5    8       I       K       ,
///        6    7       U       J       M
///        7    6       Y       H       N
///        8    5       T       G       B
///        9    4       R       F       V
///       10    3       E       D       C
///       11    2       W       S       X
///       12    1       Q       A       Z
///       13    ESCAPE  CAPS LK CTRL    SHIFT
///             /FUNC
public struct ElkKey: RawRepresentable, Hashable, Sendable, Codable {
    public var rawValue: UInt8
    public init(rawValue: UInt8) { self.rawValue = rawValue }
    init(_ column: Int, _ bit: Int) { rawValue = UInt8(bit << 4 | column) }

    public var column: Int { Int(rawValue & 0x0F) }
    public var bit: Int { Int(rawValue >> 4) }

    public static let right = ElkKey(0, 0)
    public static let copy = ElkKey(0, 1)
    public static let space = ElkKey(0, 3)
    public static let left = ElkKey(1, 0)
    public static let down = ElkKey(1, 1)
    public static let returnKey = ElkKey(1, 2)
    public static let delete = ElkKey(1, 3)
    public static let minus = ElkKey(2, 0)
    public static let up = ElkKey(2, 1)
    public static let colon = ElkKey(2, 2)
    public static let digit0 = ElkKey(3, 0)
    public static let p = ElkKey(3, 1)
    public static let semicolon = ElkKey(3, 2)
    public static let slash = ElkKey(3, 3)
    public static let digit9 = ElkKey(4, 0)
    public static let o = ElkKey(4, 1)
    public static let l = ElkKey(4, 2)
    public static let stop = ElkKey(4, 3)
    public static let digit8 = ElkKey(5, 0)
    public static let i = ElkKey(5, 1)
    public static let k = ElkKey(5, 2)
    public static let comma = ElkKey(5, 3)
    public static let digit7 = ElkKey(6, 0)
    public static let u = ElkKey(6, 1)
    public static let j = ElkKey(6, 2)
    public static let m = ElkKey(6, 3)
    public static let digit6 = ElkKey(7, 0)
    public static let y = ElkKey(7, 1)
    public static let h = ElkKey(7, 2)
    public static let n = ElkKey(7, 3)
    public static let digit5 = ElkKey(8, 0)
    public static let t = ElkKey(8, 1)
    public static let g = ElkKey(8, 2)
    public static let b = ElkKey(8, 3)
    public static let digit4 = ElkKey(9, 0)
    public static let r = ElkKey(9, 1)
    public static let f = ElkKey(9, 2)
    public static let v = ElkKey(9, 3)
    public static let digit3 = ElkKey(10, 0)
    public static let e = ElkKey(10, 1)
    public static let d = ElkKey(10, 2)
    public static let c = ElkKey(10, 3)
    public static let digit2 = ElkKey(11, 0)
    public static let w = ElkKey(11, 1)
    public static let s = ElkKey(11, 2)
    public static let x = ElkKey(11, 3)
    public static let digit1 = ElkKey(12, 0)
    public static let q = ElkKey(12, 1)
    public static let a = ElkKey(12, 2)
    public static let z = ElkKey(12, 3)
    public static let escape = ElkKey(13, 0)
    /// CAPS LK/FUNC: with SHIFT, caps lock; held, FUNC makes the digits the
    /// function keys and the letters BASIC keywords.
    public static let capsLockFunc = ElkKey(13, 1)
    public static let ctrl = ElkKey(13, 2)
    public static let shift = ElkKey(13, 3)

    /// Not in the matrix: BREAK resets the CPU (and the expansions).
    public static let breakKey = ElkKey(rawValue: 0x7F)

    public var isInMatrix: Bool { column < 14 && bit < 4 }

    /// How a character is typed: the key, and SHIFT or CTRL with it.
    public struct Typing: Sendable, Equatable {
        public var key: ElkKey
        public var shift = false
        public var ctrl = false
    }

    /// How `character` is typed on the Electron's keyboard, or nil if it
    /// can't be.
    public static func forCharacter(_ character: Character) -> Typing? {
        guard character.unicodeScalars.count == 1, let scalar = character.unicodeScalars.first else { return nil }
        var typing = elk_typing()
        guard elk_key_for_character(scalar.value, &typing) else { return nil }
        return Typing(key: ElkKey(rawValue: typing.key), shift: typing.shift, ctrl: typing.ctrl)
    }

    public static let letters: [ElkKey] = [.a, .b, .c, .d, .e, .f, .g, .h, .i, .j, .k, .l, .m,
                                    .n, .o, .p, .q, .r, .s, .t, .u, .v, .w, .x, .y, .z]
    public static let digits: [ElkKey] = [.digit1, .digit2, .digit3, .digit4, .digit5, .digit6, .digit7, .digit8, .digit9]
}

extension ElkKey {
    /// Every key, named as on the keycap, in keyboard order (for choosing
    /// keys in settings, and for agents).
    public static let catalogue: [(name: String, key: ElkKey)] = [
        ("ESCAPE", .escape), ("1 !", .digit1), ("2 \"", .digit2), ("3 #", .digit3), ("4 $", .digit4),
        ("5 %", .digit5), ("6 &", .digit6), ("7 '", .digit7), ("8 (", .digit8), ("9 )", .digit9),
        ("0 @", .digit0), ("- =", .minus), ("← ^ ~", .left), ("→ | \\", .right), ("BREAK", .breakKey),
        ("FUNC", .capsLockFunc), ("Q", .q), ("W", .w), ("E", .e), ("R", .r), ("T", .t), ("Y", .y),
        ("U", .u), ("I", .i), ("O", .o), ("P", .p), ("↑ £ {", .up), ("↓ _ }", .down), ("COPY [ ]", .copy),
        ("CTRL", .ctrl), ("A", .a), ("S", .s), ("D", .d), ("F", .f), ("G", .g), ("H", .h), ("J", .j),
        ("K", .k), ("L", .l), ("; +", .semicolon), (": *", .colon), ("RETURN", .returnKey),
        ("SHIFT", .shift), ("Z", .z), ("X", .x), ("C", .c), ("V", .v), ("B", .b), ("N", .n), ("M", .m),
        (", <", .comma), (". >", .stop), ("/ ?", .slash), ("DELETE", .delete), ("SPACE", .space),
    ]

    /// The keycap name, e.g. "RETURN" or "; +".
    public var name: String {
        Self.catalogue.first { $0.key == self }?.name ?? "&" + String(rawValue, radix: 16, uppercase: true)
    }

    /// Keys by name: "RETURN", "SHIFT", "FUNC", "A", "1", ":" and so on.
    public static func named(_ name: String) -> ElkKey? {
        UInt8(exactly: give(name) { elk_key_named($0, $1) }).map(ElkKey.init(rawValue:))
    }
}
