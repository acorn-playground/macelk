use super::m6502::{M6502AddressingMode as Mode, M6502InstructionInfo, Variant};
use super::m6502_generated::{CMOS_INFO, NMOS_INFO, ROCKWELL_INFO};

/// Disassembles 6502 instructions using a variant's instruction table.
#[derive(Clone, Copy)]
pub struct M6502Disassembler {
    pub instructions: &'static [M6502InstructionInfo; 256],
}

impl M6502Disassembler {
    pub fn new(variant: Variant) -> Self {
        M6502Disassembler {
            instructions: match variant {
                Variant::Nmos => &NMOS_INFO,
                Variant::Cmos => &CMOS_INFO,
                Variant::Rockwell => &ROCKWELL_INFO,
            },
        }
    }

    /// Disassembles the instruction at `address`, reading memory with `read` (which should have no side effects).
    /// Returns the text, e.g. "LDA $1234,X", and the instruction's length in bytes.
    pub fn disassemble(&self, address: u16, mut read: impl FnMut(u16) -> u8) -> (String, usize) {
        let info = &self.instructions[read(address) as usize];
        let b1 = read(address.wrapping_add(1));
        let b2 = read(address.wrapping_add(2));
        let word = u16::from_le_bytes([b1, b2]);
        let mnemonic = info.mnemonic.to_uppercase();

        let relative = |offset: u8, end: u16| address.wrapping_add(end).wrapping_add(offset as i8 as u16);

        let operand = match info.mode {
            Mode::Imp => String::new(),
            Mode::Acc => "A".into(),
            Mode::Imm => format!("#${b1:02X}"),
            Mode::Zpg => format!("${b1:02X}"),
            Mode::Zpx => format!("${b1:02X},X"),
            Mode::Zpy => format!("${b1:02X},Y"),
            Mode::Inx => format!("(${b1:02X},X)"),
            Mode::Iny => format!("(${b1:02X}),Y"),
            Mode::Inz => format!("(${b1:02X})"),
            Mode::Abs => format!("${word:04X}"),
            Mode::Abx => format!("${word:04X},X"),
            Mode::Aby => format!("${word:04X},Y"),
            Mode::Ind => format!("(${word:04X})"),
            Mode::Indx => format!("(${word:04X},X)"),
            Mode::Rel => format!("${:04X}", relative(b1, 2)),
            Mode::ZpgRelRockwell => format!("${b1:02X},${:04X}", relative(b2, 3)),
        };
        (if operand.is_empty() { mnemonic } else { format!("{mnemonic} {operand}") }, info.length)
    }
}
