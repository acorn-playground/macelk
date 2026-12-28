//! BBC BASIC programs as text: listing a tokenised program (as LIST does) and tokenising text (as BASIC does with each line
//! typed in).
//!
//! A program is lines of &0D, the line number (high byte first), the line's length and its tokenised text, ending with &0D
//! &FF.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasicError {
    /// A line of the text (from 1).
    BadLineNumber(usize),
    /// A BASIC line number.
    LineTooLong(usize),
}

impl fmt::Display for BasicError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BasicError::BadLineNumber(line) => {
                write!(f, "Line {line} of the text has a line number BASIC can’t use.")
            }
            BasicError::LineTooLong(number) => write!(f, "Line {number} is too long for BASIC."),
        }
    }
}

/// What a keyword does to the tokenising after it.
mod flags {
    /// Not a keyword if a letter, digit or _ follows (TRUE, but not TRUEX).
    pub const C: u8 = 0x01;
    /// Now in the middle of a statement.
    pub const M: u8 = 0x02;
    /// Now at the start of a statement.
    pub const S: u8 = 0x04;
    /// FN and PROC: the name that follows isn't tokenised.
    pub const P: u8 = 0x08;
    /// Line numbers follow (GOTO 100): they're encoded.
    pub const L: u8 = 0x10;
    /// REM and DATA: the rest of the line isn't tokenised.
    pub const R: u8 = 0x20;
    /// PAGE, PTR, TIME, LOMEM, HIMEM: &40 more at the start of a statement (being assigned to).
    pub const V: u8 = 0x40;
}
use flags::*;

/// BASIC 2's keyword table, in its order: the first that matches wins, so ENDPROC comes before END.
#[rustfmt::skip]
const KEYWORDS: [(&str, u8, u8); 121] = [
    ("AND", 0x80, 0),
    ("ABS", 0x94, 0),
    ("ACS", 0x95, 0),
    ("ADVAL", 0x96, 0),
    ("ASC", 0x97, 0),
    ("ASN", 0x98, 0),
    ("ATN", 0x99, 0),
    ("AUTO", 0xC6, L),
    ("BGET", 0x9A, C),
    ("BPUT", 0xD5, C | M),
    ("COLOUR", 0xFB, M),
    ("CALL", 0xD6, M),
    ("CHAIN", 0xD7, M),
    ("CHR$", 0xBD, 0),
    ("CLEAR", 0xD8, C),
    ("CLOSE", 0xD9, C | M),
    ("CLG", 0xDA, C),
    ("CLS", 0xDB, C),
    ("COS", 0x9B, 0),
    ("COUNT", 0x9C, C),
    ("DATA", 0xDC, R),
    ("DEG", 0x9D, 0),
    ("DEF", 0xDD, 0),
    ("DELETE", 0xC7, L),
    ("DIV", 0x81, 0),
    ("DIM", 0xDE, M),
    ("DRAW", 0xDF, M),
    ("ENDPROC", 0xE1, C),
    ("END", 0xE0, C),
    ("ENVELOPE", 0xE2, M),
    ("ELSE", 0x8B, S | L),
    ("EVAL", 0xA0, 0),
    ("ERL", 0x9E, C),
    ("ERROR", 0x85, S),
    ("EOF", 0xC5, C),
    ("EOR", 0x82, 0),
    ("ERR", 0x9F, C),
    ("EXP", 0xA1, 0),
    ("EXT", 0xA2, C),
    ("FOR", 0xE3, M),
    ("FALSE", 0xA3, C),
    ("FN", 0xA4, P),
    ("GOTO", 0xE5, M | L),
    ("GET$", 0xBE, 0),
    ("GET", 0xA5, 0),
    ("GOSUB", 0xE4, M | L),
    ("GCOL", 0xE6, M),
    ("HIMEM", 0x93, C | M | V),
    ("INPUT", 0xE8, M),
    ("IF", 0xE7, M),
    ("INKEY$", 0xBF, 0),
    ("INKEY", 0xA6, 0),
    ("INT", 0xA8, 0),
    ("INSTR(", 0xA7, 0),
    ("LIST", 0xC9, L),
    ("LINE", 0x86, 0),
    ("LOAD", 0xC8, M),
    ("LOMEM", 0x92, C | M | V),
    ("LOCAL", 0xEA, M),
    ("LEFT$(", 0xC0, 0),
    ("LEN", 0xA9, 0),
    ("LET", 0xE9, S),
    ("LOG", 0xAB, 0),
    ("LN", 0xAA, 0),
    ("MID$(", 0xC1, 0),
    ("MODE", 0xEB, M),
    ("MOD", 0x83, 0),
    ("MOVE", 0xEC, M),
    ("NEXT", 0xED, M),
    ("NEW", 0xCA, C),
    ("NOT", 0xAC, 0),
    ("OLD", 0xCB, C),
    ("ON", 0xEE, M),
    ("OFF", 0x87, 0),
    ("OR", 0x84, 0),
    ("OPENIN", 0x8E, 0),
    ("OPENOUT", 0xAE, 0),
    ("OPENUP", 0xAD, 0),
    ("OSCLI", 0xFF, M),
    ("PRINT", 0xF1, M),
    ("PAGE", 0x90, C | M | V),
    ("PTR", 0x8F, C | M | V),
    ("PI", 0xAF, C),
    ("PLOT", 0xF0, M),
    ("POINT(", 0xB0, 0),
    ("PROC", 0xF2, M | P),
    ("POS", 0xB1, C),
    ("RETURN", 0xF8, C),
    ("REPEAT", 0xF5, 0),
    ("REPORT", 0xF6, C),
    ("READ", 0xF3, M),
    ("REM", 0xF4, R),
    ("RUN", 0xF9, C),
    ("RAD", 0xB2, 0),
    ("RESTORE", 0xF7, M | L),
    ("RIGHT$(", 0xC2, 0),
    ("RND", 0xB3, C),
    ("RENUMBER", 0xCC, L),
    ("STEP", 0x88, 0),
    ("SAVE", 0xCD, M),
    ("SGN", 0xB4, 0),
    ("SIN", 0xB5, 0),
    ("SQR", 0xB6, 0),
    ("SPC", 0x89, 0),
    ("STR$", 0xC3, 0),
    ("STRING$(", 0xC4, 0),
    ("SOUND", 0xD4, M),
    ("STOP", 0xFA, C),
    ("TAN", 0xB7, 0),
    ("THEN", 0x8C, S | L),
    ("TO", 0xB8, 0),
    ("TAB(", 0x8A, 0),
    ("TRACE", 0xFC, M | L),
    ("TIME", 0x91, C | M | V),
    ("TRUE", 0xB9, C),
    ("UNTIL", 0xFD, M),
    ("USR", 0xBA, 0),
    ("VDU", 0xEF, M),
    ("VAL", 0xBB, 0),
    ("VPOS", 0xBC, C),
    ("WIDTH", 0xFE, M),
];

/// A token's keyword, for listing (pseudo-variables' &40-higher forms too, and BASIC 4's EDIT).
pub fn token_name(token: u8) -> Option<&'static str> {
    if token == 0xCE {
        return Some("EDIT");
    }
    KEYWORDS.iter().find(|&&(_, t, flags)| t == token || flags & V != 0 && t + 0x40 == token).map(|&(word, ..)| word)
}

// Listing

/// Whether `bytes` look like a tokenised program: well-formed lines through to the end marker.
pub fn is_program(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i + 1 < bytes.len() && bytes[i] == 0x0D {
        if bytes[i + 1] == 0xFF {
            return true;
        }
        match bytes.get(i + 3) {
            Some(&length) if length >= 4 => i += length as usize,
            _ => return false,
        }
    }
    false
}

/// The program as text, a line per line, as LIST shows it (with the line numbers right-aligned in 5 columns if `padded`).
pub fn list(program: &[u8], padded: bool) -> String {
    let mut text = String::new();
    let mut i = 0;
    while i + 3 < program.len() && program[i] == 0x0D && program[i + 1] != 0xFF {
        let number = u16::from_be_bytes([program[i + 1], program[i + 2]]);
        let length = program[i + 3] as usize;
        if length < 4 {
            break;
        }
        text += &if padded { format!("{number:5}") } else { number.to_string() };
        text += &list_line(&program[i + 4..(i + length).min(program.len())]);
        text.push('\n');
        i += length;
    }
    text
}

/// A line's tokenised text (without its number) as LIST shows it.
pub fn list_line(line: &[u8]) -> String {
    let mut text = String::new();
    let mut quoted = false;
    let mut literal = false;
    let mut i = 0;
    while i < line.len() {
        let byte = line[i];
        i += 1;
        if byte == b'"' {
            quoted = !quoted;
        }
        if quoted || literal || byte < 0x80 {
            text.push(byte as char);
            continue;
        }
        if byte == 0x8D
            && let Some(&encoded) = line[i..].first_chunk()
        {
            text += &decode_line_number(encoded).to_string();
            i += 3;
            continue;
        }
        match token_name(byte) {
            Some(name) => text += name,
            None => text.push(byte as char),
        }
        if byte == 0xF4 || byte == 0xDC {
            literal = true;
        }
    }
    text
}

// Line numbers after GOTO etc.

fn encode_line_number(number: u16) -> [u8; 3] {
    let [low, high] = number.to_le_bytes();
    [((low & 0xC0) >> 2 | (high & 0xC0) >> 4) ^ 0x54, low & 0x3F | 0x40, high & 0x3F | 0x40]
}

fn decode_line_number([a, b, c]: [u8; 3]) -> u16 {
    let top = a ^ 0x54;
    u16::from_le_bytes([top << 2 & 0xC0 | b & 0x3F, top << 4 & 0xC0 | c & 0x3F])
}

// Tokenising

/// Tokenises a program's text: a line per line, each starting with its number (lines without one are numbered on from the
/// last, in tens). Blank lines are skipped.
pub fn tokenise(text: &str) -> Result<Vec<u8>, BasicError> {
    let mut program = Vec::new();
    for line in numbered_lines(text)? {
        let body = tokenise_line(&line.body);
        if body.len() + 4 > 255 {
            return Err(BasicError::LineTooLong(line.number as usize));
        }
        let [low, high] = line.number.to_le_bytes();
        program.extend_from_slice(&[0x0D, high, low, body.len() as u8 + 4]);
        program.extend_from_slice(&body);
    }
    program.extend_from_slice(&[0x0D, 0xFF]);
    Ok(program)
}

/// For each line of a program's text with something on it, which line of the text it is (from 1), and its BASIC line
/// number. As `tokenise` numbers them.
pub fn line_numbers(text: &str) -> Result<Vec<(usize, u16)>, BasicError> {
    Ok(numbered_lines(text)?.into_iter().map(|line| (line.text_line, line.number)).collect())
}

struct NumberedLine {
    text_line: usize,
    number: u16,
    /// The text after the number.
    body: Vec<u8>,
}

/// The text's lines, numbered.
fn numbered_lines(text: &str) -> Result<Vec<NumberedLine>, BasicError> {
    let mut result = Vec::new();
    let mut last = 0;
    for (index, line) in text.replace("\r\n", "\n").replace('\r', "\n").split('\n').enumerate() {
        let text_line = index + 1;
        let bytes: Vec<u8> = line.chars().map(|c| c as u32 as u8).skip_while(|&c| c == b' ').collect();
        if bytes.is_empty() {
            continue;
        }
        let digits = bytes.iter().take_while(|c| c.is_ascii_digit()).count();
        let number = if digits == 0 {
            last + 10
        } else {
            bytes[..digits].iter().fold(0u32, |n, &c| n.saturating_mul(10).saturating_add((c - b'0') as u32))
        };
        if number > 32767 {
            return Err(BasicError::BadLineNumber(text_line));
        }
        last = number;
        result.push(NumberedLine { text_line, number: number as u16, body: bytes[digits..].to_vec() });
    }
    Ok(result)
}

fn is_identifier_character(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// How many of the bytes from the start pass.
fn run(bytes: &[u8], passes: impl Fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|&&c| passes(c)).count()
}

/// One line's statements, as BASIC tokenises them.
pub fn tokenise_line(line: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = line;
    let mut at_start = true;
    let mut line_numbers = false;
    while let Some(&c) = rest.first() {
        // How much of the line goes in as it is.
        let count = match c {
            // A string.
            b'"' => rest[1..].iter().position(|&c| c == b'"').map_or(rest.len(), |end| end + 2),
            b':' => {
                out.push(c);
                rest = &rest[1..];
                at_start = true;
                line_numbers = false;
                continue;
            }
            b' ' => {
                out.push(c);
                rest = &rest[1..];
                continue;
            }
            // A star command.
            b'*' if at_start => {
                out.extend_from_slice(rest);
                break;
            }
            // Hex.
            b'&' => 1 + run(&rest[1..], |c| matches!(c, b'0'..=b'9' | b'A'..=b'F')),
            b'0'..=b'9' | b'.' => {
                let count = run(rest, |c| c.is_ascii_digit() || c == b'.');
                let digits = std::str::from_utf8(&rest[..count]).unwrap_or_default();
                match digits.parse::<u32>() {
                    Ok(number) if line_numbers && number <= 32767 => {
                        out.push(0x8D);
                        out.extend_from_slice(&encode_line_number(number as u16));
                    }
                    _ => {
                        out.extend_from_slice(&rest[..count]);
                        line_numbers = false;
                    }
                }
                rest = &rest[count..];
                at_start = false;
                continue;
            }
            b',' => {
                out.push(c);
                rest = &rest[1..];
                at_start = false;
                continue;
            }
            _ => {
                if let Some((word, token, flags)) = keyword(rest) {
                    out.push(if flags & V != 0 && at_start { token + 0x40 } else { token });
                    rest = &rest[word.len()..];
                    if flags & R != 0 {
                        out.extend_from_slice(rest);
                        break;
                    }
                    if flags & P != 0 {
                        let (name, after) = rest.split_at(run(rest, is_identifier_character));
                        out.extend_from_slice(name);
                        rest = after;
                    }
                    if flags & M != 0 {
                        at_start = false;
                    }
                    if flags & S != 0 {
                        at_start = true;
                    }
                    line_numbers = flags & L != 0;
                    continue;
                }
                // A variable's name, or anything else.
                run(rest, is_identifier_character).max(1)
            }
        };
        out.extend_from_slice(&rest[..count]);
        rest = &rest[count..];
        at_start = false;
        line_numbers = false;
    }
    out
}

/// The keyword at the start of `text`, if there's one. (Only the first that matches is looked at: if it's not a keyword
/// here, for what follows it, nor is a shorter one.)
fn keyword(text: &[u8]) -> Option<(&'static str, u8, u8)> {
    let &(word, token, flags) = KEYWORDS.iter().find(|(word, ..)| text.starts_with(word.as_bytes()))?;
    let runs_on = text.get(word.len()).is_some_and(|&c| is_identifier_character(c));
    (flags & C == 0 || !runs_on).then_some((word, token, flags))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenises_as_basic_does() {
        let line = |text: &str| tokenise_line(text.as_bytes());
        assert_eq!(line("PRINT\"PRINT\""), b"\xF1\"PRINT\"");
        assert_eq!(line("PAGE=PAGE"), b"\xD0=\x90");
        assert_eq!(line("TRUEX=TRUE"), b"TRUEX=\xB9");
        assert_eq!(line("IFA GOTO100,20.5"), b"\xE7A \xE5\x8D\x44\x64\x40,20.5");
        assert_eq!(line("ENDPROC:END"), b"\xE1:\xE0");
        assert_eq!(line("DEFPROCEND:*RUN PRINT"), b"\xDD\xF2END:*RUN PRINT");
        assert_eq!(line("A=&FFOR2"), b"A=&FF\x842");
        assert_eq!(line("REM GOTO 10"), b"\xF4 GOTO 10");
    }

    #[test]
    fn a_program_lists_as_it_was_written() {
        let text = "10MODE2\n20PRINT\"Hello\":GOTO20\n32767REM the end: PRINT\n";
        let program = tokenise(text).unwrap();
        assert!(is_program(&program));
        assert_eq!(list(&program, false), text);
        assert!(list(&program, true).starts_with("   10MODE2\n"));
        assert_eq!(line_numbers("\r\nA=1\r100B=2\n C=3").unwrap(), [(2, 10), (3, 100), (4, 110)]);
        assert_eq!(tokenise("40000PRINT"), Err(BasicError::BadLineNumber(1)));
    }

    #[test]
    fn line_numbers_survive_their_encoding() {
        for number in 0..=32767 {
            assert_eq!(decode_line_number(encode_line_number(number)), number);
        }
    }
}
