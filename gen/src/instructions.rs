//! Instruction set definitions for the 6502 code generator.
//!
//! Derived from b2's 6502_gen.cpp (Copyright (C) Tom Seddon, GPLv3).

use std::collections::BTreeMap;

use Mode::*;

/// Addressing mode, plus a few pseudo-modes for instructions whose bus behaviour differs from the standard sequence for
/// their mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[rustfmt::skip]
pub enum Mode {
    Abs, Abx, Aby, Acc, Imm, Imp, Ind, Indx, Inx, Iny, Inz, Rel, Zpg, Zpx, Zpy,
    Nop11Cmos, Nop22Cmos, Nop23Cmos, Nop24Cmos, Nop34Cmos, Nop38Cmos,
    Abx2Cmos,
    AbxBrokenNmos, AbyBrokenNmos, InyBrokenNmos,
    ZpgRelRockwell,
}

impl Mode {
    /// Name used in generated state names, e.g. "ABX_BROKEN_NMOS".
    pub(crate) fn state_stem(self) -> String {
        match self {
            Nop11Cmos => "NOP11_CMOS".into(),
            Nop22Cmos => "NOP22_CMOS".into(),
            Nop23Cmos => "NOP23_CMOS".into(),
            Nop24Cmos => "NOP24_CMOS".into(),
            Nop34Cmos => "NOP34_CMOS".into(),
            Nop38Cmos => "NOP38_CMOS".into(),
            Abx2Cmos => "ABX2_CMOS".into(),
            AbxBrokenNmos => "ABX_BROKEN_NMOS".into(),
            AbyBrokenNmos => "ABY_BROKEN_NMOS".into(),
            InyBrokenNmos => "INY_BROKEN_NMOS".into(),
            ZpgRelRockwell => "ZPG_REL_ROCKWELL".into(),
            _ => format!("{self:?}").to_uppercase(),
        }
    }

    /// The mode a disassembler should show for this pseudo-mode.
    pub(crate) fn disassembly_mode(self) -> Mode {
        match self {
            Nop11Cmos => Imp,
            Nop22Cmos | Nop23Cmos | Nop24Cmos => Zpg,
            Nop34Cmos | Nop38Cmos => Abs,
            Abx2Cmos | AbxBrokenNmos => Abx,
            AbyBrokenNmos => Aby,
            InyBrokenNmos => Iny,
            _ => self,
        }
    }

    pub(crate) fn num_bytes(self) -> usize {
        match self {
            Acc | Imp | Nop11Cmos => 1,
            Imm | Inx | Iny | InyBrokenNmos | Inz | Rel | Zpg | Zpx | Zpy | Nop22Cmos | Nop23Cmos | Nop24Cmos => 2,
            Abs | Abx | Aby | AbxBrokenNmos | AbyBrokenNmos | Ind | Indx | Nop34Cmos | Nop38Cmos | Abx2Cmos
            | ZpgRelRockwell => 3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstrType {
    Unknown,
    R,
    W,
    Branch,
    Imp,
    Push,
    Pop,
    Rmw,
}

impl InstrType {
    fn stem(self) -> &'static str {
        match self {
            InstrType::Unknown => "unknown",
            InstrType::R => "R",
            InstrType::W => "W",
            InstrType::Branch => "Branch",
            InstrType::Imp => "IMP",
            InstrType::Push => "Push",
            InstrType::Pop => "Pop",
            InstrType::Rmw => "RMW",
        }
    }
}

#[rustfmt::skip]
const INSTR_TYPES: &[(InstrType, &[&str])] = &[
    (InstrType::R, &["adc", "and", "bit", "cmp", "cpx", "cpy", "eor", "lda", "ldx", "ldy", "ora", "sbc",
                     "bit_cmos",
                     "lax", "asr", "arr", "ane", "lxa", "sbx", "anc", "lds"]),
    (InstrType::W, &["sta", "stx", "sty",
                     "sax", "sha", "shy", "shx", "shs",
                     "stz"]),
    (InstrType::Branch, &["bcc", "bcs", "beq", "bmi", "bne", "bpl", "bvc", "bvs",
                          "bra",
                          "bbr0", "bbr1", "bbr2", "bbr3", "bbr4", "bbr5", "bbr6", "bbr7",
                          "bbs0", "bbs1", "bbs2", "bbs3", "bbs4", "bbs5", "bbs6", "bbs7"]),
    (InstrType::Imp, &["clc", "cld", "clv", "dex", "dey", "inx", "iny", "sec", "sed", "sei", "tax", "tay", "tsx", "txa",
                       "txs", "tya",
                       "cli"]),
    (InstrType::Push, &["pha", "php", "phx", "phy"]),
    (InstrType::Pop, &["pla", "plp", "plx", "ply"]),
    (InstrType::Rmw, &["asl", "dec", "inc", "lsr", "rol", "ror",
                       "slo", "rla", "sre", "rra", "dcp", "isb",
                       "trb", "tsb",
                       "rmb0", "rmb1", "rmb2", "rmb3", "rmb4", "rmb5", "rmb6", "rmb7",
                       "smb0", "smb1", "smb2", "smb3", "smb4", "smb5", "smb6", "smb7"]),
];

#[derive(Clone, Debug)]
pub struct Instr {
    pub mnemonic: String,
    pub mode: Mode,
    pub cmos: bool,
    pub undocumented: bool,
    pub rockwell: bool,
}

impl Instr {
    fn new(mnemonic: &str, mode: Mode) -> Self {
        Instr { mnemonic: mnemonic.into(), mode, cmos: false, undocumented: false, rockwell: false }
    }

    fn kind(&self) -> InstrType {
        if self.mnemonic == "nop" {
            return if self.mode == Imp { InstrType::Imp } else { InstrType::R };
        }
        if self.mode == Acc {
            return InstrType::Imp;
        }
        INSTR_TYPES
            .iter()
            .find(|(_, names)| names.contains(&self.mnemonic.as_str()))
            .map_or(InstrType::Unknown, |(kind, _)| *kind)
    }

    fn is_shift(&self) -> bool {
        ["asl", "lsr", "rol", "ror"].contains(&self.mnemonic.as_str())
    }

    fn is_bcd(&self) -> bool {
        self.mnemonic == "adc" || self.mnemonic == "sbc"
    }

    /// Mnemonic for disassembly, e.g. "bit_cmos" -> "bit".
    pub fn disassembly_mnemonic(&self) -> &str {
        self.mnemonic.strip_suffix("_cmos").unwrap_or(&self.mnemonic)
    }

    /// The name of the first state of the bus sequence, and the name of the operation (the ALU part) if there is one.
    pub(crate) fn t0_and_op(&self) -> (String, Option<String>) {
        if self.mnemonic == "brk" {
            return (if self.cmos { "BRK_CMOS_0" } else { "Interrupt_0" }.into(), None);
        }

        let kind = self.kind();
        if kind == InstrType::Unknown {
            return match self.mnemonic.as_str() {
                "rts" | "rti" | "jsr" => (self.mnemonic.to_uppercase() + "_0", None),
                "jmp" => {
                    let mut stem = format!("JMP_{}", self.mode.state_stem());
                    if self.cmos && self.mode == Ind {
                        stem += "_CMOS";
                    }
                    (stem + "_0", None)
                }
                "hlt" => ("HLT_0".into(), None),
                other => panic!("no sequence for {other}"),
            };
        }

        // Op names as the Swift core's enum cases had them: "adc", "aslA", "adcCMOS", ... (Their order there gives the
        // values save states hold.)
        let mut op = self.mnemonic.clone();
        if let Some(stem) = op.strip_suffix("_cmos") {
            op = format!("{stem}CMOS");
        }
        if self.rockwell && op.len() == 4 && op.ends_with(|c: char| c.is_ascii_digit()) {
            op.pop();
        }

        let t0;
        if self.mode == Imp || self.mode == Rel {
            t0 = format!("{}_0", kind.stem());
        } else if self.mode == Acc {
            t0 = "IMP_0".into();
            op += "A";
        } else {
            let mut m = self.mode;
            let mut suffix = "";
            if self.cmos {
                let indexed = [Abx, Aby, Iny].contains(&m);
                if m == Abx && self.is_shift() {
                    // 1 cycle shorter when no page boundary is crossed, unlike the other RMW instructions.
                    m = Abx2Cmos;
                } else if self.is_bcd() {
                    // 1 cycle extra in decimal mode, and different flags.
                    suffix = "_BCD_CMOS";
                    op += "CMOS";
                } else if kind == InstrType::Rmw
                    || (kind == InstrType::W && indexed)
                    || (kind == InstrType::R && indexed)
                {
                    suffix = "_CMOS";
                }
            }
            t0 = format!("{}_{}{}_0", kind.stem(), m.state_stem(), suffix);
        }
        (t0, Some(op))
    }
}

// Instruction tables

pub type Instructions = BTreeMap<u8, Instr>;

fn table(entries: &[(u8, &str, Mode)]) -> Instructions {
    entries.iter().map(|&(opcode, mnemonic, mode)| (opcode, Instr::new(mnemonic, mode))).collect()
}

#[rustfmt::skip]
fn defined_instructions() -> Instructions {
    table(&[
        (0x00, "brk", Imp), (0x01, "ora", Inx), (0x05, "ora", Zpg), (0x06, "asl", Zpg),
        (0x08, "php", Imp), (0x09, "ora", Imm), (0x0a, "asl", Acc), (0x0d, "ora", Abs),
        (0x0e, "asl", Abs), (0x10, "bpl", Rel), (0x11, "ora", Iny), (0x15, "ora", Zpx),
        (0x16, "asl", Zpx), (0x18, "clc", Imp), (0x19, "ora", Aby), (0x1d, "ora", Abx),
        (0x1e, "asl", Abx), (0x20, "jsr", Abs), (0x21, "and", Inx), (0x24, "bit", Zpg),
        (0x25, "and", Zpg), (0x26, "rol", Zpg), (0x28, "plp", Imp), (0x29, "and", Imm),
        (0x2a, "rol", Acc), (0x2c, "bit", Abs), (0x2d, "and", Abs), (0x2e, "rol", Abs),
        (0x30, "bmi", Rel), (0x31, "and", Iny), (0x35, "and", Zpx), (0x36, "rol", Zpx),
        (0x38, "sec", Imp), (0x39, "and", Aby), (0x3d, "and", Abx), (0x3e, "rol", Abx),
        (0x40, "rti", Imp), (0x41, "eor", Inx), (0x45, "eor", Zpg), (0x46, "lsr", Zpg),
        (0x48, "pha", Imp), (0x49, "eor", Imm), (0x4a, "lsr", Acc), (0x4c, "jmp", Abs),
        (0x4d, "eor", Abs), (0x4e, "lsr", Abs), (0x50, "bvc", Rel), (0x51, "eor", Iny),
        (0x55, "eor", Zpx), (0x56, "lsr", Zpx), (0x58, "cli", Imp), (0x59, "eor", Aby),
        (0x5d, "eor", Abx), (0x5e, "lsr", Abx), (0x60, "rts", Imp), (0x61, "adc", Inx),
        (0x65, "adc", Zpg), (0x66, "ror", Zpg), (0x68, "pla", Imp), (0x69, "adc", Imm),
        (0x6a, "ror", Acc), (0x6c, "jmp", Ind), (0x6d, "adc", Abs), (0x6e, "ror", Abs),
        (0x70, "bvs", Rel), (0x71, "adc", Iny), (0x75, "adc", Zpx), (0x76, "ror", Zpx),
        (0x78, "sei", Imp), (0x79, "adc", Aby), (0x7d, "adc", Abx), (0x7e, "ror", Abx),
        (0x81, "sta", Inx), (0x84, "sty", Zpg), (0x85, "sta", Zpg), (0x86, "stx", Zpg),
        (0x88, "dey", Imp), (0x8a, "txa", Imp), (0x8c, "sty", Abs), (0x8d, "sta", Abs),
        (0x8e, "stx", Abs), (0x90, "bcc", Rel), (0x91, "sta", Iny), (0x94, "sty", Zpx),
        (0x95, "sta", Zpx), (0x96, "stx", Zpy), (0x98, "tya", Imp), (0x99, "sta", Aby),
        (0x9a, "txs", Imp), (0x9d, "sta", Abx), (0xa0, "ldy", Imm), (0xa1, "lda", Inx),
        (0xa2, "ldx", Imm), (0xa4, "ldy", Zpg), (0xa5, "lda", Zpg), (0xa6, "ldx", Zpg),
        (0xa8, "tay", Imp), (0xa9, "lda", Imm), (0xaa, "tax", Imp), (0xac, "ldy", Abs),
        (0xad, "lda", Abs), (0xae, "ldx", Abs), (0xb0, "bcs", Rel), (0xb1, "lda", Iny),
        (0xb4, "ldy", Zpx), (0xb5, "lda", Zpx), (0xb6, "ldx", Zpy), (0xb8, "clv", Imp),
        (0xb9, "lda", Aby), (0xba, "tsx", Imp), (0xbc, "ldy", Abx), (0xbd, "lda", Abx),
        (0xbe, "ldx", Aby), (0xc0, "cpy", Imm), (0xc1, "cmp", Inx), (0xc4, "cpy", Zpg),
        (0xc5, "cmp", Zpg), (0xc6, "dec", Zpg), (0xc8, "iny", Imp), (0xc9, "cmp", Imm),
        (0xca, "dex", Imp), (0xcc, "cpy", Abs), (0xcd, "cmp", Abs), (0xce, "dec", Abs),
        (0xd0, "bne", Rel), (0xd1, "cmp", Iny), (0xd5, "cmp", Zpx), (0xd6, "dec", Zpx),
        (0xd8, "cld", Imp), (0xd9, "cmp", Aby), (0xdd, "cmp", Abx), (0xde, "dec", Abx),
        (0xe0, "cpx", Imm), (0xe1, "sbc", Inx), (0xe4, "cpx", Zpg), (0xe5, "sbc", Zpg),
        (0xe6, "inc", Zpg), (0xe8, "inx", Imp), (0xe9, "sbc", Imm), (0xea, "nop", Imp),
        (0xec, "cpx", Abs), (0xed, "sbc", Abs), (0xee, "inc", Abs), (0xf0, "beq", Rel),
        (0xf1, "sbc", Iny), (0xf5, "sbc", Zpx), (0xf6, "inc", Zpx), (0xf8, "sed", Imp),
        (0xf9, "sbc", Aby), (0xfd, "sbc", Abx), (0xfe, "inc", Abx),
    ])
}

#[rustfmt::skip]
fn undocumented_nmos_instructions() -> Instructions {
    let mut result = table(&[
        (0x0c, "nop", Abs),
        (0x07, "slo", Zpg), (0x17, "slo", Zpx), (0x03, "slo", Inx), (0x13, "slo", Iny),
        (0x0f, "slo", Abs), (0x1f, "slo", Abx), (0x1b, "slo", Aby),
        (0x27, "rla", Zpg), (0x37, "rla", Zpx), (0x23, "rla", Inx), (0x33, "rla", Iny),
        (0x2f, "rla", Abs), (0x3f, "rla", Abx), (0x3b, "rla", Aby),
        (0x47, "sre", Zpg), (0x57, "sre", Zpx), (0x43, "sre", Inx), (0x53, "sre", Iny),
        (0x4f, "sre", Abs), (0x5f, "sre", Abx), (0x5b, "sre", Aby),
        (0x67, "rra", Zpg), (0x77, "rra", Zpx), (0x63, "rra", Inx), (0x73, "rra", Iny),
        (0x6f, "rra", Abs), (0x7f, "rra", Abx), (0x7b, "rra", Aby),
        (0xc7, "dcp", Zpg), (0xd7, "dcp", Zpx), (0xc3, "dcp", Inx), (0xd3, "dcp", Iny),
        (0xcf, "dcp", Abs), (0xdf, "dcp", Abx), (0xdb, "dcp", Aby),
        (0xe7, "isb", Zpg), (0xf7, "isb", Zpx), (0xe3, "isb", Inx), (0xf3, "isb", Iny),
        (0xef, "isb", Abs), (0xff, "isb", Abx), (0xfb, "isb", Aby),
        (0x87, "sax", Zpg), (0x97, "sax", Zpy), (0x83, "sax", Inx), (0x8f, "sax", Abs),
        (0xa7, "lax", Zpg), (0xb7, "lax", Zpy), (0xa3, "lax", Inx), (0xb3, "lax", Iny),
        (0xaf, "lax", Abs), (0xbf, "lax", Aby),
        (0x4b, "asr", Imm), (0x6b, "arr", Imm), (0x8b, "ane", Imm), (0xab, "lxa", Imm),
        (0xcb, "sbx", Imm),
        (0x93, "sha", InyBrokenNmos), (0x9f, "sha", AbyBrokenNmos), (0x9c, "shy", AbxBrokenNmos),
        (0x9e, "shx", AbyBrokenNmos), (0x9b, "shs", AbyBrokenNmos),
        (0x0b, "anc", Imm), (0x2b, "anc", Imm), (0xbb, "lds", Aby), (0xeb, "sbc", Imm),
    ]);

    for opcode in [0x1a, 0x3a, 0x5a, 0x7a, 0xda, 0xfa] { result.insert(opcode, Instr::new("nop", Imp)); }
    for opcode in [0x80, 0x82, 0x89, 0xc2, 0xe2] { result.insert(opcode, Instr::new("nop", Imm)); }
    for opcode in [0x04, 0x44, 0x64] { result.insert(opcode, Instr::new("nop", Zpg)); }
    // b2 has these as zp,Y; the indexing register is X on real hardware, which matters when the dummy read hits I/O.
    for opcode in [0x14, 0x34, 0x54, 0x74, 0xd4, 0xf4] { result.insert(opcode, Instr::new("nop", Zpx)); }
    for opcode in [0x1c, 0x3c, 0x5c, 0x7c, 0xdc, 0xfc] { result.insert(opcode, Instr::new("nop", Abx)); }
    for opcode in [0x02, 0x12, 0x22, 0x32, 0x42, 0x52, 0x62, 0x72, 0x92, 0xb2, 0xd2, 0xf2] {
        result.insert(opcode, Instr::new("hlt", Imp));
    }

    for instr in result.values_mut() { instr.undocumented = true; }
    result
}

fn nmos_instructions() -> Instructions {
    let mut result = defined_instructions();
    for (opcode, instr) in undocumented_nmos_instructions() {
        assert!(result.insert(opcode, instr).is_none(), "opcode defined twice");
    }
    result
}

#[rustfmt::skip]
fn cmos_instructions() -> Instructions {
    let mut result = defined_instructions();
    result.extend(table(&[
        (0xda, "phx", Imp), (0x5a, "phy", Imp), (0xfa, "plx", Imp), (0x7a, "ply", Imp),
        (0x64, "stz", Zpg), (0x74, "stz", Zpx), (0x9c, "stz", Abs), (0x9e, "stz", Abx),
        (0x14, "trb", Zpg), (0x1c, "trb", Abs), (0x04, "tsb", Zpg), (0x0c, "tsb", Abs),
        (0x80, "bra", Rel),
        (0x72, "adc", Inz), (0x32, "and", Inz), (0xd2, "cmp", Inz), (0x52, "eor", Inz),
        (0xb2, "lda", Inz), (0x12, "ora", Inz), (0xf2, "sbc", Inz), (0x92, "sta", Inz),
        (0x89, "bit_cmos", Imm), (0x34, "bit", Zpx), (0x3c, "bit", Abx),
        (0x3a, "dec", Acc), (0x1a, "inc", Acc), (0x7c, "jmp", Indx),
    ]));

    for lsn in [0x03, 0x07, 0x0b, 0x0f] {
        for msn in 0..16u8 {
            result.insert(msn << 4 | lsn, Instr::new("nop", Nop11Cmos));
        }
    }
    for opcode in [0x02, 0x22, 0x42, 0x62, 0x82, 0xc2, 0xe2] { result.insert(opcode, Instr::new("nop", Nop22Cmos)); }
    result.insert(0x44, Instr::new("nop", Nop23Cmos));
    for opcode in [0x54, 0xd4, 0xf4] { result.insert(opcode, Instr::new("nop", Nop24Cmos)); }
    result.insert(0x5c, Instr::new("nop", Nop38Cmos));
    for opcode in [0xdc, 0xfc] { result.insert(opcode, Instr::new("nop", Nop34Cmos)); }

    assert!(result.len() == 256, "CMOS table incomplete");
    for instr in result.values_mut() { instr.cmos = true; }
    result
}

fn rockwell_instructions() -> Instructions {
    let mut result = cmos_instructions();
    for bit in 0..8u8 {
        for (base, mode, base_opcode) in
            [("rmb", Zpg, 0x07), ("smb", Zpg, 0x87), ("bbr", ZpgRelRockwell, 0x0f), ("bbs", ZpgRelRockwell, 0x8f)]
        {
            let mut instr = Instr::new(&format!("{base}{bit}"), mode);
            instr.rockwell = true;
            // b2 leaves these flagged NMOS, which gives RMB/SMB the NMOS write-twice RMW sequence. Every 65C02 RMW does
            // read-read-write, so use the CMOS sequence.
            instr.cmos = true;
            result.insert(base_opcode | bit << 4, instr);
        }
    }
    result
}

/// A CPU variant to generate an opcode table for.
pub struct Config {
    pub name: &'static str,
    pub instructions: Instructions,
}

pub fn all_configs() -> Vec<Config> {
    vec![
        Config { name: "nmos", instructions: nmos_instructions() },
        Config { name: "cmos", instructions: cmos_instructions() },
        Config { name: "rockwell", instructions: rockwell_instructions() },
    ]
}
