//! The Electron's keyboard.

use serde::{Deserialize, Serialize};

/// A key on the Electron's keyboard: its place in the matrix, bit << 4 | column. The CPU reads the keyboard in paged ROM
/// pages 8 and 9: each of address lines A0-A13 held low selects a column, and the data bus's low four bits are the keys
/// down in the columns selected.
///
/// ```text
/// column  bit 0   bit 1   bit 2   bit 3
///    0    →       COPY            SPACE
///    1    ←       ↓       RETURN  DELETE
///    2    -       ↑       :
///    3    0       P       ;       /
///    4    9       O       L       .
///    5    8       I       K       ,
///    6    7       U       J       M
///    7    6       Y       H       N
///    8    5       T       G       B
///    9    4       R       F       V
///   10    3       E       D       C
///   11    2       W       S       X
///   12    1       Q       A       Z
///   13    ESCAPE  CAPS LK CTRL    SHIFT
///         /FUNC
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ElkKey(pub u8);

/// How a character is typed: the key, and SHIFT or CTRL with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typing {
    pub key: ElkKey,
    pub shift: bool,
    pub ctrl: bool,
}

#[rustfmt::skip]
impl ElkKey {
    pub const RIGHT: ElkKey = ElkKey::at(0, 0);
    pub const COPY: ElkKey = ElkKey::at(0, 1);
    pub const SPACE: ElkKey = ElkKey::at(0, 3);
    pub const LEFT: ElkKey = ElkKey::at(1, 0);
    pub const DOWN: ElkKey = ElkKey::at(1, 1);
    pub const RETURN: ElkKey = ElkKey::at(1, 2);
    pub const DELETE: ElkKey = ElkKey::at(1, 3);
    pub const MINUS: ElkKey = ElkKey::at(2, 0);
    pub const UP: ElkKey = ElkKey::at(2, 1);
    pub const COLON: ElkKey = ElkKey::at(2, 2);
    pub const DIGIT_0: ElkKey = ElkKey::at(3, 0);
    pub const P: ElkKey = ElkKey::at(3, 1);
    pub const SEMICOLON: ElkKey = ElkKey::at(3, 2);
    pub const SLASH: ElkKey = ElkKey::at(3, 3);
    pub const DIGIT_9: ElkKey = ElkKey::at(4, 0);
    pub const O: ElkKey = ElkKey::at(4, 1);
    pub const L: ElkKey = ElkKey::at(4, 2);
    pub const STOP: ElkKey = ElkKey::at(4, 3);
    pub const DIGIT_8: ElkKey = ElkKey::at(5, 0);
    pub const I: ElkKey = ElkKey::at(5, 1);
    pub const K: ElkKey = ElkKey::at(5, 2);
    pub const COMMA: ElkKey = ElkKey::at(5, 3);
    pub const DIGIT_7: ElkKey = ElkKey::at(6, 0);
    pub const U: ElkKey = ElkKey::at(6, 1);
    pub const J: ElkKey = ElkKey::at(6, 2);
    pub const M: ElkKey = ElkKey::at(6, 3);
    pub const DIGIT_6: ElkKey = ElkKey::at(7, 0);
    pub const Y: ElkKey = ElkKey::at(7, 1);
    pub const H: ElkKey = ElkKey::at(7, 2);
    pub const N: ElkKey = ElkKey::at(7, 3);
    pub const DIGIT_5: ElkKey = ElkKey::at(8, 0);
    pub const T: ElkKey = ElkKey::at(8, 1);
    pub const G: ElkKey = ElkKey::at(8, 2);
    pub const B: ElkKey = ElkKey::at(8, 3);
    pub const DIGIT_4: ElkKey = ElkKey::at(9, 0);
    pub const R: ElkKey = ElkKey::at(9, 1);
    pub const F: ElkKey = ElkKey::at(9, 2);
    pub const V: ElkKey = ElkKey::at(9, 3);
    pub const DIGIT_3: ElkKey = ElkKey::at(10, 0);
    pub const E: ElkKey = ElkKey::at(10, 1);
    pub const D: ElkKey = ElkKey::at(10, 2);
    pub const C: ElkKey = ElkKey::at(10, 3);
    pub const DIGIT_2: ElkKey = ElkKey::at(11, 0);
    pub const W: ElkKey = ElkKey::at(11, 1);
    pub const S: ElkKey = ElkKey::at(11, 2);
    pub const X: ElkKey = ElkKey::at(11, 3);
    pub const DIGIT_1: ElkKey = ElkKey::at(12, 0);
    pub const Q: ElkKey = ElkKey::at(12, 1);
    pub const A: ElkKey = ElkKey::at(12, 2);
    pub const Z: ElkKey = ElkKey::at(12, 3);
    pub const ESCAPE: ElkKey = ElkKey::at(13, 0);
    /// CAPS LK/FUNC: with SHIFT, caps lock; held, FUNC makes the digits the function keys and the letters BASIC keywords.
    pub const CAPS_LOCK_FUNC: ElkKey = ElkKey::at(13, 1);
    pub const CTRL: ElkKey = ElkKey::at(13, 2);
    pub const SHIFT: ElkKey = ElkKey::at(13, 3);

    /// Not in the matrix: BREAK resets the CPU (and the expansions).
    pub const BREAK: ElkKey = ElkKey(0x7F);

    pub const LETTERS: [ElkKey; 26] = [
        Self::A, Self::B, Self::C, Self::D, Self::E, Self::F, Self::G, Self::H, Self::I, Self::J, Self::K, Self::L, Self::M,
        Self::N, Self::O, Self::P, Self::Q, Self::R, Self::S, Self::T, Self::U, Self::V, Self::W, Self::X, Self::Y, Self::Z,
    ];
    /// 1 to 9.
    pub const DIGITS: [ElkKey; 9] = [
        Self::DIGIT_1, Self::DIGIT_2, Self::DIGIT_3, Self::DIGIT_4, Self::DIGIT_5, Self::DIGIT_6, Self::DIGIT_7,
        Self::DIGIT_8, Self::DIGIT_9,
    ];
}

impl ElkKey {
    const fn at(column: u8, bit: u8) -> Self {
        ElkKey(bit << 4 | column)
    }

    pub fn column(self) -> usize {
        (self.0 & 0x0F) as usize
    }

    pub fn bit(self) -> u8 {
        self.0 >> 4
    }

    pub fn is_in_matrix(self) -> bool {
        self.column() < 14 && self.bit() < 4
    }

    /// How `character` is typed on the Electron's keyboard, or None if it can't be.
    pub fn for_character(character: char) -> Option<Typing> {
        let plain = |key| Some(Typing { key, shift: false, ctrl: false });
        let shifted = |key| Some(Typing { key, shift: true, ctrl: false });
        let ctrl = |key| Some(Typing { key, shift: false, ctrl: true });
        match character {
            '£' => shifted(Self::UP),
            'a'..='z' => plain(Self::LETTERS[(character as u8 - b'a') as usize]),
            'A'..='Z' => shifted(Self::LETTERS[(character as u8 - b'A') as usize]),
            '0' => plain(Self::DIGIT_0),
            '1'..='9' => plain(Self::DIGITS[(character as u8 - b'1') as usize]),
            ' ' => plain(Self::SPACE),
            '\r' => plain(Self::RETURN),
            '\n' => plain(Self::RETURN),
            '!' => shifted(Self::DIGIT_1),
            '"' => shifted(Self::DIGIT_2),
            '#' => shifted(Self::DIGIT_3),
            '$' => shifted(Self::DIGIT_4),
            '%' => shifted(Self::DIGIT_5),
            '&' => shifted(Self::DIGIT_6),
            '\'' => shifted(Self::DIGIT_7),
            '(' => shifted(Self::DIGIT_8),
            ')' => shifted(Self::DIGIT_9),
            '@' => shifted(Self::DIGIT_0),
            '*' => shifted(Self::COLON),
            ':' => plain(Self::COLON),
            '+' => shifted(Self::SEMICOLON),
            ';' => plain(Self::SEMICOLON),
            ',' => plain(Self::COMMA),
            '<' => shifted(Self::COMMA),
            '-' => plain(Self::MINUS),
            '=' => shifted(Self::MINUS),
            '.' => plain(Self::STOP),
            '>' => shifted(Self::STOP),
            '/' => plain(Self::SLASH),
            '?' => shifted(Self::SLASH),
            // The symbols on the cursor keys and COPY.
            '|' => shifted(Self::RIGHT),
            '\\' => ctrl(Self::RIGHT),
            '^' => shifted(Self::LEFT),
            '~' => ctrl(Self::LEFT),
            '_' => shifted(Self::DOWN),
            '}' => ctrl(Self::DOWN),
            '{' => ctrl(Self::UP),
            '[' => shifted(Self::COPY),
            ']' => ctrl(Self::COPY),
            '\x1B' => plain(Self::ESCAPE),
            '\x7F' => plain(Self::DELETE),
            '\x08' => plain(Self::DELETE),
            _ => None,
        }
    }

    /// Keys by name: "RETURN", "SHIFT", "FUNC", "A", "1", ":" and so on.
    pub fn named(name: &str) -> Option<ElkKey> {
        Some(match name.to_uppercase().as_str() {
            "RETURN" | "ENTER" => Self::RETURN,
            "SPACE" => Self::SPACE,
            "SHIFT" => Self::SHIFT,
            "CTRL" | "CONTROL" => Self::CTRL,
            "ESCAPE" | "ESC" => Self::ESCAPE,
            "DELETE" => Self::DELETE,
            "COPY" => Self::COPY,
            "FUNC" | "CAPSLOCK" | "CAPSLK" => Self::CAPS_LOCK_FUNC,
            "BREAK" => Self::BREAK,
            "UP" => Self::UP,
            "DOWN" => Self::DOWN,
            "LEFT" => Self::LEFT,
            "RIGHT" => Self::RIGHT,
            _ => {
                let mut characters = name.chars();
                let (Some(character), None) = (characters.next(), characters.next()) else { return None };
                return Self::for_character(character).map(|typing| typing.key);
            }
        })
    }
}
