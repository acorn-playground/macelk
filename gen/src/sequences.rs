//! Per-cycle bus sequences for the regular instruction groups.
//!
//! Derived from b2's 6502_gen.cpp (Copyright (C) Tom Seddon, GPLv3). The irregular sequences (branches, interrupts, most
//! CMOS indexed modes, the broken NMOS SHx stores) are hand-written in the core's cpu/m6502_special.rs.
//!
//! Each cycle is one bus access: an address to put on the bus in phase 1, and what to do with the data bus in phase 2.
//! The opcode fetch (T0) is implicit.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Write,
    ReadData,
    /// A data read that's a dummy if there was a carry in the address calculation.
    ReadDataNoCarry,
    ReadInstruction,
    ReadAddress,
    ReadDummy,
}

#[derive(Clone, Copy)]
pub struct Cycle {
    pub kind: Kind,
    /// Address expression: see `Emitter::address_code`.
    pub addr: &'static str,
    /// Write source or read destination ("" for none): see `Emitter::what_source` and `what_dest`.
    pub what: &'static str,
    /// Action after the access: "" (none), call, maybeCall, callBCDCMOS, jmp, reset.
    pub action: &'static str,
}

const fn cycle(kind: Kind, addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    Cycle { kind, addr, what, action }
}
const fn w(addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    cycle(Kind::Write, addr, what, action)
}
const fn rd(addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    cycle(Kind::ReadData, addr, what, action)
}
const fn rn(addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    cycle(Kind::ReadDataNoCarry, addr, what, action)
}
const fn ri(addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    cycle(Kind::ReadInstruction, addr, what, action)
}
const fn ra(addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    cycle(Kind::ReadAddress, addr, what, action)
}
const fn ru(addr: &'static str, what: &'static str, action: &'static str) -> Cycle {
    cycle(Kind::ReadDummy, addr, what, action)
}

pub struct BusSequence {
    pub stem: &'static str,
    pub description: &'static str,
    pub cycles: Vec<Cycle>,
    /// Index register for indexed addressing: "x", "y" or "".
    pub index: &'static str,
}

#[rustfmt::skip]
pub fn all_sequences() -> Vec<BusSequence> {
    let mut s = Vec::new();
    let mut g = |stem, description, cycles: &[Cycle], index| {
        s.push(BusSequence { stem, description, cycles: cycles.to_vec(), index });
    };

    // 1-byte instructions.
    g("IMP", "1-byte instructions", &[ri("pc", "data!", "call")], "");

    // Read instructions.
    g("R_IMM", "Read/Immediate", &[ri("pc++", "data", "call")], "");
    g("R_ZPG", "Read/Zero page", &[ri("pc++", "adl", ""), rd("adl", "data", "call")], "");
    g("R_ABS", "Read/Absolute", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), rd("ad", "data", "call")], "");
    g("R_INX", "Read/Indirect,X", &[ri("pc++", "ial", ""), ru("ial", "data!", ""), ra("ial+x", "adl", ""), ra("ial+x+1", "adh", ""), rd("ad", "data", "call")], "");
    let r_abs_indexed = [ri("pc++", "adl", ""), ri("pc++", "adh", ""), rn("1.ad+index", "data!", "maybeCall"), rd("2.ad+index", "data", "call")];
    g("R_ABX", "Read/Absolute,X", &r_abs_indexed, "x");
    g("R_ABY", "Read/Absolute,Y", &r_abs_indexed, "y");
    let r_zpg_indexed = [ri("pc++", "adl", ""), ru("adl", "data!", ""), rd("adl+index", "data", "call")];
    g("R_ZPX", "Read/Zero page,X", &r_zpg_indexed, "x");
    g("R_ZPY", "Read/Zero page,Y", &r_zpg_indexed, "y");
    g("R_INY", "Read/Indirect,Y", &[ri("pc++", "ial", ""), ra("ial", "adl", ""), ra("ial+1", "adh", ""), rn("1.ad+index", "data!", "maybeCall"), rd("2.ad+index", "data", "call")], "y");
    g("R_INZ", "Read/Indirect Zero Page", &[ri("pc++", "ial", ""), ra("ial", "adl", ""), ra("ial+1", "adh", ""), rd("ad", "data", "call")], "");

    // Read instructions with BCD (CMOS). The extra decimal-mode cycle is a
    // dummy read of the next opcode.
    g("R_IMM_BCD_CMOS", "Read/Immediate (CMOS BCD)", &[ri("pc++", "data", "callBCDCMOS"), ru("pc", "", "")], "");
    g("R_ZPG_BCD_CMOS", "Read/Zero page (CMOS BCD)", &[ri("pc++", "adl", ""), rd("adl", "data", "callBCDCMOS"), ru("pc", "", "")], "");
    g("R_ABS_BCD_CMOS", "Read/Absolute (CMOS BCD)", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), rd("ad", "data", "callBCDCMOS"), ru("pc", "", "")], "");
    g("R_INX_BCD_CMOS", "Read/Indirect,X (CMOS BCD)", &[ri("pc++", "ial", ""), ru("ial", "data!", ""), ra("ial+x", "adl", ""), ra("ial+x+1", "adh", ""), rd("ad", "data", "callBCDCMOS"), ru("pc", "", "")], "");
    let r_zpg_indexed_bcdcmos = [ri("pc++", "adl", ""), ru("adl", "data!", ""), ra("adl+index", "data", "callBCDCMOS"), rd("pc", "", "")];
    g("R_ZPX_BCD_CMOS", "Read/Zero page,X (CMOS BCD)", &r_zpg_indexed_bcdcmos, "x");
    g("R_INZ_BCD_CMOS", "Read/Indirect Zero Page (CMOS BCD)", &[ri("pc++", "ial", ""), ra("ial", "adl", ""), ra("ial+1", "adh", ""), rd("ad", "data", "callBCDCMOS"), ru("pc", "", "")], "");

    // Write instructions.
    g("W_ZPG", "Write/Zero page", &[ri("pc++", "adl", "call"), w("adl", "data", "")], "");
    g("W_ABS", "Write/Absolute", &[ri("pc++", "adl", ""), ri("pc++", "adh", "call"), w("ad", "data", "")], "");
    g("W_INX", "Write/Indirect,X", &[ri("pc++", "ial", ""), ru("ial", "data!", ""), ra("ial+x", "adl", ""), ra("ial+x+1", "adh", "call"), w("ad", "data", "")], "");
    let w_abs_indexed = [ri("pc++", "adl", ""), ri("pc++", "adh", ""), ru("1.ad+index", "data!", "call"), w("2.ad+index", "data", "")];
    g("W_ABX", "Write/Absolute,X", &w_abs_indexed, "x");
    g("W_ABY", "Write/Absolute,Y", &w_abs_indexed, "y");
    let w_zpg_indexed = [ri("pc++", "adl", ""), ru("adl", "data", "call"), w("adl+index", "data", "")];
    g("W_ZPX", "Write/Zero page,X", &w_zpg_indexed, "x");
    g("W_ZPY", "Write/Zero page,Y", &w_zpg_indexed, "y");
    g("W_INY", "Write/Indirect,Y", &[ri("pc++", "ial", ""), ra("ial", "adl", ""), ra("ial+1", "adh", ""), ru("1.ad+index", "data", "call"), w("2.ad+index", "data", "")], "y");
    g("W_INZ", "Write/Indirect Zero Page", &[ri("pc++", "ial", ""), ra("ial", "adl", ""), ra("ial+1", "adh", "call"), w("ad", "data", "")], "");

    // Read-modify-write instructions (NMOS: the unmodified value is written
    // back before the modified one).
    g("RMW_ZPG", "Read-modify-write/Zero page", &[ri("pc++", "adl", ""), rd("adl", "data!", ""), w("adl", "data!", "call"), w("adl", "data", "")], "");
    g("RMW_ABS", "Read-modify-write/Absolute", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), rd("ad", "data!", ""), w("ad", "data!", "call"), w("ad", "data", "")], "");
    g("RMW_ZPX", "Read-modify-write/Zero page,X", &[ri("pc++", "adl", ""), ru("adl", "data", ""), rd("adl+index", "data!", ""), w("adl+index", "data!", "call"), w("adl+index", "data", "")], "x");
    g("RMW_ABX", "Read-modify-write/Absolute,X", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), ru("1.ad+index", "data!", ""), rd("2.ad+index", "data!", ""), w("2.ad+index", "data!", "call"), w("2.ad+index", "data", "")], "x");
    g("RMW_ABY", "Read-modify-write/Absolute,Y", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), ru("1.ad+index", "data!", ""), rd("2.ad+index", "data!", ""), w("2.ad+index", "data!", "call"), w("2.ad+index", "data", "")], "y");
    g("RMW_INX", "Read-modify-write/Indirect,X", &[ri("pc++", "ial", ""), ru("ial", "data!", ""), ra("ial+x", "adl", ""), ra("ial+x+1", "adh", ""), rd("ad", "data", ""), w("ad", "data", "call"), w("ad", "data", "")], "x");
    g("RMW_INY", "Read-modify-write/Indirect,Y", &[ri("pc++", "ial", ""), ra("ial", "adl", ""), ra("ial+1", "adh", ""), ru("1.ad+index", "data", ""), rd("2.ad+index", "data", ""), w("2.ad+index", "data", "call"), w("2.ad+index", "data", "")], "y");

    // Read-modify-write instructions (CMOS: the data address is read twice).
    g("RMW_ZPG_CMOS", "Read-modify-write/Zero page (CMOS)", &[ri("pc++", "adl", ""), rd("adl", "data!", ""), ru("adl", "data!", "call"), w("adl", "data", "")], "");
    g("RMW_ABS_CMOS", "Read-modify-write/Absolute (CMOS)", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), rd("ad", "data!", ""), ru("ad", "data!", "call"), w("ad", "data", "")], "");
    g("RMW_ZPX_CMOS", "Read-modify-write/Zero page,X (CMOS)", &[ri("pc++", "adl", ""), ru("pba", "data!", ""), rd("adl+index", "data", ""), ru("adl+index", "data", "call"), w("adl+index", "data", "")], "x");

    // Stack.
    g("Push", "Push instructions", &[ri("pc", "data!", "call"), w("sp--", "data", "")], "");
    g("Pop", "Pop instructions", &[ri("pc", "data!", ""), rd("sp++", "data!", ""), rd("sp", "data", "call")], "");

    // Special cases.
    g("JSR", "JSR", &[ri("pc++", "adl", ""), ru("sp", "data!", ""), w("sp--", "pch", ""), w("sp--", "pcl", ""), ri("pc++", "adh", "jmp")], "");
    g("Reset", "Reset", &[ri("pc", "data!", ""), rd("sp--", "pch", ""), rd("sp--", "pcl", ""), rd("sp--", "data", "reset"), ra("resl", "pcl", ""), ra("resh", "pch", "")], "");
    g("RTI", "RTI", &[ri("pc", "data!", ""), rd("sp++", "data", ""), rd("sp++", "p", ""), rd("sp++", "pcl", ""), rd("sp", "pch", "")], "");
    g("JMP_ABS", "JMP absolute", &[ri("pc++", "adl", ""), ri("pc++", "adh", "jmp")], "");
    g("JMP_IND", "JMP indirect", &[ri("pc++", "ial", ""), ri("pc++", "iah", ""), ra("ia", "pcl", ""), ra("ia+1(nocarry)", "pch", "")], "");
    g("JMP_IND_CMOS", "JMP indirect (CMOS)", &[ri("pc++", "ial", ""), ri("pc++", "iah", ""), ra("ia", "pcl", ""), ru("ia+1", "pch", ""), ra("ia+1", "pch", "")], "");
    g("JMP_INDX", "JMP (indirect,X)", &[ri("pc++", "ial", ""), ri("pc++", "iah", ""), ru("1.ia+x_cmos", "data!", ""), ra("2.ia+x_cmos", "pcl", ""), ra("3.ia+x_cmos", "pch", "")], "x");
    g("RTS", "RTS", &[ri("pc", "data!", ""), rd("sp++", "data", ""), rd("sp++", "pcl", ""), rd("sp", "pch", ""), rd("pc++", "data", "")], "");

    // CMOS NOPs.
    g("R_NOP11_CMOS", "CMOS NOP (1 byte, 1 cycle)", &[], "");
    g("R_NOP22_CMOS", "CMOS NOP (2 bytes, 2 cycles)", &[ri("pc++", "data", "")], "");
    g("R_NOP23_CMOS", "CMOS NOP (2 bytes, 3 cycles)", &[ri("pc", "data", ""), ri("pc++", "data", "")], "");
    g("R_NOP24_CMOS", "CMOS NOP (2 bytes, 4 cycles)", &[ri("pc", "data", ""), ri("pc", "data", ""), ri("pc++", "data", "")], "");
    g("R_NOP34_CMOS", "CMOS NOP (3 bytes, 4 cycles)", &[ri("pc++", "adl", ""), ri("pc++", "adh", ""), ri("ad", "data!", "")], "");
    g("R_NOP38_CMOS", "CMOS NOP (3 bytes, 8 cycles)", &[ri("pc", "data", ""), ri("pc", "data", ""), ri("pc", "data", ""), ri("pc", "data", ""), ri("pc", "data", ""), ri("pc++", "data", ""), ri("pc++", "data", "")], "");

    s
}

/// States written by hand in cpu/m6502_special.rs. Listed here so the generated State enum includes them.
#[rustfmt::skip]
pub fn handwritten_states() -> Vec<String> {
    let mut names = Vec::new();
    let mut add = |stem: &str, suffixes: &[&str]| names.extend(suffixes.iter().map(|s| format!("{stem}_{s}")));
    add("Branch", &["0", "1", "2", "3"]);
    add("Branch_ZPG_REL_ROCKWELL", &["0", "1", "2", "3"]);
    for reg in ["X", "Y"] {
        add(&format!("R_AB{reg}_CMOS"), &["0", "1", "2", "3_AC0", "3_AC1", "4_AC1"]);
        add(&format!("W_AB{reg}_CMOS"), &["0", "1", "2", "3", "4"]);
        add(&format!("R_AB{reg}_BCD_CMOS"), &["0", "1", "2_D0", "2_D1", "3_D0_AC0", "3_D0_AC1", "4_D0_AC1",
                                    "3_D1_AC0", "3_D1_AC1", "4_D1_AC0", "4_D1_AC1", "5_D1_AC1"]);
        add(&format!("W_AB{reg}_BROKEN_NMOS"), &["0", "1", "2", "3", "4"]);
    }
    add("RMW_ABX_CMOS", &["0", "1", "2", "3", "4", "5", "6"]);
    add("RMW_ABX2_CMOS", &["0", "1", "2", "3_AC0", "4_AC0", "5_AC0", "3_AC1", "4_AC1", "5_AC1", "6_AC1"]);
    add("R_INY_CMOS", &["0", "1", "2", "3", "4_AC0", "4_AC1", "5_AC1"]);
    add("R_INY_BCD_CMOS", &["0", "1", "2", "3_D0", "3_D1", "4_D0_AC0", "4_D0_AC1", "5_D0_AC1",
                           "4_D1_AC0", "5_D1_AC0", "4_D1_AC1", "5_D1_AC1", "6_D1_AC1"]);
    add("W_INY_CMOS", &["0", "1", "2", "3", "4", "5"]);
    add("W_INY_BROKEN_NMOS", &["0", "1", "2", "3", "4", "5"]);
    add("HLT", &["0", "1", "2", "3", "4"]);
    add("Interrupt", &["0", "1", "2", "3", "4", "5", "6"]);
    add("InterruptCMOS", &["0", "1", "2", "3", "4", "5", "6"]);
    add("BRK_CMOS", &["0", "1", "2", "3", "4", "5", "6"]);
    names
}
