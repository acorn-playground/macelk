//! Cycle-accurate 6502/65C02 core.
//!
//! A port of b2's 6502 simulator (Copyright (C) Tom Seddon, GPLv3).
//!
//! The CPU never touches memory itself. Each call to `tick` runs phase 2 of the current cycle and phase 1 of the next,
//! leaving `abus` and `access` describing the next bus access. The host then performs it: for a read, it puts the value
//! into `dbus`; for a write, it stores `dbus`. Because the host sees every cycle, it can stretch cycles (1MHz bus) and
//! keep devices in step.
//!
//! Most per-cycle sequences are generated (m6502_generated.rs, from gen/); the irregular ones are in m6502_special.rs.
//! Each sequence does the bus work and calls `execute` for the ALU part.
//!
//! Interrupts are checked in phase 1 of each instruction's last cycle. A pending IRQ/NMI clears `d1x1`, and
//! `next_instruction` then starts the interrupt sequence instead of fetching an opcode.

use super::m6502_generated::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// NMOS 6502 with undocumented instructions (BBC Model B).
    Nmos,
    /// CMOS 65C02/65SC12 without the Rockwell bit instructions (Master 128).
    Cmos,
    /// Rockwell 65C02 (6502 Second Processor).
    Rockwell,
}

/// (The values are what save states hold.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BusAccess {
    Write,
    Data,
    /// Instruction operand fetch.
    Instruction,
    /// Indirect address fetch.
    Address,
    /// A dummy access whose result is ignored.
    Dummy,
    /// Opcode fetch: the CPU is about to execute the instruction at `abus`.
    Opcode,
    /// Opcode fetch that's been discarded because an interrupt is due.
    Interrupt,
}

#[derive(Clone, Copy)]
pub(super) struct OpcodeEntry {
    pub t0: State,
    pub op: Op,
}

#[derive(Clone)]
pub struct M6502 {
    pub(super) variant: Variant,

    // Pins
    /// Address of the pending bus access.
    pub abus: u16,
    /// Data for a pending write, or the value read for a pending read.
    pub dbus: u8,
    /// Type of the pending bus access.
    pub access: BusAccess,

    // Registers
    pub a: u8,
    pub x: u8,
    pub y: u8,
    /// Stack pointer (low byte; the stack is always in page 1).
    pub s: u8,
    pub pc: u16,

    pub c: bool,
    pub z: bool,
    pub i: bool,
    pub d: bool,
    pub v: bool,
    pub n: bool,

    // Internal state
    /// Data address.
    pub(crate) ad: u16,
    /// Indirect address.
    pub(crate) ia: u16,
    /// Operand, or result to write.
    pub(crate) data: u8,
    pub(crate) opcode: u8,
    pub(crate) op: Op,
    /// Carry out of the low byte in an indexed address calculation.
    pub(crate) acarry: bool,
    /// Low when an interrupt is due. Also the B flag in pushed P.
    pub(crate) d1x1: bool,
    pub(crate) state: State,
    /// NMOS interrupt sequence: true to use the NMI vector.
    pub(crate) nmi_vector: bool,
    /// NMOS BRK/IRQ sequence: an NMI edge arrived during the vector fetch, and is kept if NMI is still asserted a cycle
    /// later.
    pub(crate) nmi_recheck: bool,

    /// IRQ/NMI requests seen since the last check, one bit per device.
    pub(crate) irq_flags: u8,
    pub(crate) nmi_flags: u8,
    /// Current IRQ/NMI levels, one bit per device.
    pub(crate) device_irq_flags: u8,
    pub(crate) device_nmi_flags: u8,

    /// Address of the last opcode fetched.
    pub(crate) opcode_pc: u16,

    pub(super) opcodes: &'static [OpcodeEntry; 256],
    interrupt_state: State,
    xaa_magic: u8,
}

impl M6502 {
    pub fn new(variant: Variant) -> Self {
        let (opcodes, interrupt_state, xaa_magic) = match variant {
            Variant::Nmos => (&NMOS_OPCODES, State::Interrupt_0, 0xEE),
            Variant::Cmos => (&CMOS_OPCODES, State::InterruptCMOS_0, 0),
            Variant::Rockwell => (&ROCKWELL_OPCODES, State::InterruptCMOS_0, 0),
        };
        let mut cpu = M6502 {
            variant,
            abus: 0,
            dbus: 0,
            access: BusAccess::Opcode,
            a: 0,
            x: 0,
            y: 0,
            s: 0,
            pc: 0,
            c: false,
            z: false,
            i: false,
            d: false,
            v: false,
            n: false,
            ad: 0,
            ia: 0,
            data: 0,
            opcode: 0,
            op: Op::None,
            acarry: false,
            d1x1: true,
            state: State::Decode,
            nmi_vector: false,
            nmi_recheck: false,
            irq_flags: 0,
            nmi_flags: 0,
            device_irq_flags: 0,
            device_nmi_flags: 0,
            opcode_pc: 0,
            opcodes,
            interrupt_state,
            xaa_magic,
        };
        cpu.reset();
        cpu
    }

    pub fn variant(&self) -> Variant {
        self.variant
    }

    /// Address of the last opcode fetched.
    pub fn opcode_pc(&self) -> u16 {
        self.opcode_pc
    }

    // Control

    /// Starts the reset sequence. It sets I (and on CMOS clears D); the other registers are left as they are, as on the
    /// real chip.
    pub fn reset(&mut self) {
        self.d1x1 = true;
        self.state = State::Reset_0;
    }

    /// Puts the CPU in the state it would be in after executing a HLT/KIL instruction.
    pub fn halt(&mut self) {
        self.abus = 0xFFFF;
        self.access = BusAccess::Dummy;
        self.state = State::HLT_4;
    }

    /// True when the pending access is an opcode fetch: the previous instruction has finished and `abus` is the address
    /// of the next one.
    #[inline(always)]
    pub fn is_about_to_execute(&self) -> bool {
        self.access == BusAccess::Opcode
    }

    /// Abandons whatever the CPU was doing and sets up an opcode fetch from `address`, as if an instruction had just
    /// finished there. Any pending interrupt is forgotten. On return, `abus` is `address` and `access` is `Opcode`.
    pub fn start_at(&mut self, address: u16) {
        self.d1x1 = true;
        self.pc = address;
        self.next_instruction();
    }

    /// Restarts execution at `address`. Only valid when `is_about_to_execute`.
    pub fn jump_to(&mut self, address: u16) {
        assert!(self.is_about_to_execute());
        self.pc = address;
        self.next_instruction();
    }

    /// Asserts or releases IRQ for the devices in `mask`.
    #[inline]
    pub fn set_irq(&mut self, mask: u8, asserted: bool) {
        debug_assert!(mask != 0);
        if asserted {
            self.device_irq_flags |= mask;
        } else {
            self.device_irq_flags &= !mask;
        }
        self.irq_flags = self.device_irq_flags;
    }

    /// Asserts or releases NMI for the devices in `mask`. NMI is edge triggered: only a device going from released to
    /// asserted causes one.
    #[inline]
    pub fn set_nmi(&mut self, mask: u8, asserted: bool) {
        debug_assert!(mask != 0);
        if asserted {
            self.nmi_flags |= !self.device_nmi_flags & mask;
            self.device_nmi_flags |= mask;
        } else {
            self.device_nmi_flags &= !mask;
        }
    }

    /// The status register as the CPU would push it with PHP.
    pub fn p(&self) -> u8 {
        0x20 | (self.n as u8) << 7
            | (self.v as u8) << 6
            | (self.d1x1 as u8) << 4
            | (self.d as u8) << 3
            | (self.i as u8) << 2
            | (self.z as u8) << 1
            | self.c as u8
    }

    // Helpers for the state machine

    #[inline(always)]
    pub fn set_p(&mut self, value: u8) {
        self.n = value & 0x80 != 0;
        self.v = value & 0x40 != 0;
        self.d = value & 0x08 != 0;
        self.i = value & 0x04 != 0;
        self.z = value & 0x02 != 0;
        self.c = value & 0x01 != 0;
    }

    #[inline(always)]
    pub(super) fn check_for_interrupts(&mut self) {
        // (nmi_flags is reset by the interrupt sequence.)
        if (self.irq_flags != 0 && !self.i) || self.nmi_flags != 0 {
            self.d1x1 = false;
        }
    }

    /// Phase 1 of T0: fetch the next opcode, or start an interrupt.
    #[inline(always)]
    pub(super) fn next_instruction(&mut self) {
        self.abus = self.pc;
        if !self.d1x1 {
            self.access = BusAccess::Interrupt;
            self.state = self.interrupt_state;
        } else {
            self.pc = self.pc.wrapping_add(1);
            self.opcode_pc = self.abus;
            self.access = BusAccess::Opcode;
            self.state = State::Decode;
        }
    }

    #[inline(always)]
    fn set_nz(&mut self, value: u8) {
        self.n = value & 0x80 != 0;
        self.z = value == 0;
    }

    #[inline(always)]
    fn compare(&mut self, reg: u8) {
        self.c = reg >= self.data;
        self.z = reg == self.data;
        self.n = reg.wrapping_sub(self.data) & 0x80 != 0;
    }

    #[inline(always)]
    fn asl(&mut self, value: u8) -> u8 {
        self.c = value & 0x80 != 0;
        let result = value << 1;
        self.set_nz(result);
        result
    }

    #[inline(always)]
    fn lsr(&mut self, value: u8) -> u8 {
        self.c = value & 1 != 0;
        let result = value >> 1;
        self.set_nz(result);
        result
    }

    #[inline(always)]
    fn rol(&mut self, value: u8) -> u8 {
        let result = value << 1 | self.c as u8;
        self.c = value & 0x80 != 0;
        self.set_nz(result);
        result
    }

    #[inline(always)]
    fn ror(&mut self, value: u8) -> u8 {
        let result = value >> 1 | (self.c as u8) << 7;
        self.c = value & 1 != 0;
        self.set_nz(result);
        result
    }

    #[inline(always)]
    fn adc_binary(&mut self) {
        let (a, data) = (self.a, self.data);
        let result = a as u16 + data as u16 + self.c as u16;
        let low = result as u8;
        self.set_nz(low);
        self.c = result > 0xFF;
        self.v = !(a ^ data) & (a ^ low) & 0x80 != 0;
        self.a = low;
    }

    #[inline(always)]
    fn sbc_binary(&mut self) {
        let (a, data) = (self.a, self.data);
        let result = a as u16 + !data as u16 + self.c as u16;
        let low = result as u8;
        self.set_nz(low);
        self.c = result > 0xFF;
        self.v = (a ^ data) & (a ^ low) & 0x80 != 0;
        self.a = low;
    }

    /// The decimal sum before its top digit's adjusted.
    fn adc_decimal(&self) -> u32 {
        let (a, data) = (self.a as u32, self.data as u32);
        let mut low = (a & 0xF) + (data & 0xF) + self.c as u32;
        if low > 9 {
            low += 6;
        }
        (low & 0xF) + (a & 0xF0) + (data & 0xF0) + if low <= 0xF { 0 } else { 0x10 }
    }

    fn adc_nmos(&mut self) {
        if !self.d {
            return self.adc_binary();
        }
        let (a, data) = (self.a as u32, self.data as u32);
        let mut tmp = self.adc_decimal();
        self.z = (a + data + self.c as u32) & 0xFF == 0;
        self.n = tmp & 0x80 != 0;
        self.v = (a ^ tmp) & 0x80 != 0 && (a ^ data) & 0x80 == 0;
        if tmp & 0x1F0 > 0x90 {
            tmp += 0x60;
        }
        self.c = tmp & 0xFF0 > 0xF0;
        self.a = tmp as u8;
    }

    fn adc_cmos(&mut self) {
        if !self.d {
            return self.adc_binary();
        }
        let (a, data) = (self.a as u32, self.data as u32);
        let mut tmp = self.adc_decimal();
        self.v = (a ^ tmp) & (!a ^ data) & 0x80 != 0;
        self.c = false;
        if tmp & 0x1F0 > 0x90 {
            tmp += 0x60;
            self.c = true;
        }
        self.a = tmp as u8;
        self.set_nz(self.a);
    }

    fn sbc_nmos(&mut self) {
        if !self.d {
            return self.sbc_binary();
        }
        let (a, data) = (self.a as u32, self.data as u32);
        let result = a + !self.data as u32 + self.c as u32;
        let mut tmp = (a & 0xF).wrapping_sub(data & 0xF).wrapping_sub(!self.c as u32);
        if tmp & 0x10 != 0 {
            tmp = (tmp.wrapping_sub(6) & 0xF) | (a & 0xF0).wrapping_sub(data & 0xF0).wrapping_sub(0x10);
        } else {
            tmp = (tmp & 0xF) | (a & 0xF0).wrapping_sub(data & 0xF0);
        }
        if tmp & 0x100 != 0 {
            tmp = tmp.wrapping_sub(0x60);
        }
        let low = result as u8;
        self.set_nz(low);
        self.c = result > 0xFF;
        self.v = (a ^ low as u32) & 0x80 != 0 && (a ^ data) & 0x80 != 0;
        self.a = tmp as u8;
    }

    fn sbc_cmos(&mut self) {
        if !self.d {
            return self.sbc_binary();
        }
        let (a, data, borrow) = (self.a as i32, self.data as i32, !self.c as i32);
        let al = (a & 0xF) - (data & 0xF) - borrow;
        let mut result = a - data - borrow;
        self.v = (a ^ data) & (a ^ (result & 0xFF)) & 0x80 != 0;
        self.c = result & 0x100 == 0;
        if result < 0 {
            result -= 0x60;
        }
        if al < 0 {
            result -= 0x06;
        }
        self.a = result as u8;
        self.set_nz(self.a);
    }

    fn arr(&mut self) {
        // From 64doc; passes the Lorenz test suite.
        if self.d {
            let t = self.a & self.data;
            let (ah, al) = (t >> 4, t & 15);
            self.a = t >> 1 | (self.c as u8) << 7;
            self.set_nz(self.a);
            self.v = (self.a ^ t) & 0x40 != 0;
            if al + (al & 1) > 5 {
                self.a = (self.a & 0xF0) | (self.a.wrapping_add(6) & 0x0F);
            }
            self.c = ah + (ah & 1) > 5;
            if self.c {
                self.a = self.a.wrapping_add(0x60);
            }
        } else {
            self.a &= self.data;
            self.a = self.ror(self.a);
            self.c = self.a & 0x40 != 0;
            self.v = ((self.a >> 6) ^ (self.a >> 5)) & 1 != 0;
        }
    }

    /// Bit for the Rockwell bit instructions.
    #[inline(always)]
    fn opcode_bit(&self) -> u8 {
        1 << (self.opcode >> 4 & 7)
    }

    /// What the NMOS SHx instructions AND the value they store with: the address's high byte plus one.
    #[inline(always)]
    fn shx_mask(&self) -> u8 {
        ((self.ad >> 8) as u8).wrapping_add(1)
    }

    /// Performs the ALU part of an instruction.
    ///
    /// Read instructions take their operand from `data`; write instructions put the value to write in `data`; RMW
    /// instructions modify `data`; branches set `data` non-zero if the branch is taken.
    #[inline(always)]
    pub(super) fn execute(&mut self, op: Op) {
        match op {
            Op::None | Op::Nop => {}

            // Implied.
            Op::Clc => self.c = false,
            Op::Cld => self.d = false,
            Op::Cli => self.i = false,
            Op::Clv => self.v = false,
            Op::Sec => self.c = true,
            Op::Sed => self.d = true,
            Op::Sei => self.i = true,
            Op::Tax => {
                self.x = self.a;
                self.set_nz(self.x);
            }
            Op::Tay => {
                self.y = self.a;
                self.set_nz(self.y);
            }
            Op::Tsx => {
                self.x = self.s;
                self.set_nz(self.x);
            }
            Op::Txa => {
                self.a = self.x;
                self.set_nz(self.a);
            }
            Op::Txs => self.s = self.x,
            Op::Tya => {
                self.a = self.y;
                self.set_nz(self.a);
            }
            Op::Inx => {
                self.x = self.x.wrapping_add(1);
                self.set_nz(self.x);
            }
            Op::Iny => {
                self.y = self.y.wrapping_add(1);
                self.set_nz(self.y);
            }
            Op::Dex => {
                self.x = self.x.wrapping_sub(1);
                self.set_nz(self.x);
            }
            Op::Dey => {
                self.y = self.y.wrapping_sub(1);
                self.set_nz(self.y);
            }

            // Read.
            Op::Adc => self.adc_nmos(),
            Op::AdcCmos => self.adc_cmos(),
            Op::Sbc => self.sbc_nmos(),
            Op::SbcCmos => self.sbc_cmos(),
            Op::And => {
                self.a &= self.data;
                self.set_nz(self.a);
            }
            Op::Eor => {
                self.a ^= self.data;
                self.set_nz(self.a);
            }
            Op::Ora => {
                self.a |= self.data;
                self.set_nz(self.a);
            }
            Op::Bit => {
                self.z = self.a & self.data == 0;
                self.n = self.data & 0x80 != 0;
                self.v = self.data & 0x40 != 0;
            }
            Op::BitCmos => {
                // BIT immediate only affects Z.
                self.z = self.a & self.data == 0;
            }
            Op::Cmp => self.compare(self.a),
            Op::Cpx => self.compare(self.x),
            Op::Cpy => self.compare(self.y),
            Op::Lda => {
                self.a = self.data;
                self.set_nz(self.a);
            }
            Op::Ldx => {
                self.x = self.data;
                self.set_nz(self.x);
            }
            Op::Ldy => {
                self.y = self.data;
                self.set_nz(self.y);
            }

            // Read-modify-write.
            Op::Asl => self.data = self.asl(self.data),
            Op::AslA => self.a = self.asl(self.a),
            Op::Lsr => self.data = self.lsr(self.data),
            Op::LsrA => self.a = self.lsr(self.a),
            Op::Rol => self.data = self.rol(self.data),
            Op::RolA => self.a = self.rol(self.a),
            Op::Ror => self.data = self.ror(self.data),
            Op::RorA => self.a = self.ror(self.a),
            Op::Inc => {
                self.data = self.data.wrapping_add(1);
                self.set_nz(self.data);
            }
            Op::IncA => {
                self.a = self.a.wrapping_add(1);
                self.set_nz(self.a);
            }
            Op::Dec => {
                self.data = self.data.wrapping_sub(1);
                self.set_nz(self.data);
            }
            Op::DecA => {
                self.a = self.a.wrapping_sub(1);
                self.set_nz(self.a);
            }
            Op::Trb => {
                self.z = self.data & self.a == 0;
                self.data &= !self.a;
            }
            Op::Tsb => {
                self.z = self.data & self.a == 0;
                self.data |= self.a;
            }

            // Write.
            Op::Sta => self.data = self.a,
            Op::Stx => self.data = self.x,
            Op::Sty => self.data = self.y,
            Op::Stz => self.data = 0,

            // Branches.
            Op::Bcc => self.data = !self.c as u8,
            Op::Bcs => self.data = self.c as u8,
            Op::Beq => self.data = self.z as u8,
            Op::Bne => self.data = !self.z as u8,
            Op::Bmi => self.data = self.n as u8,
            Op::Bpl => self.data = !self.n as u8,
            Op::Bvc => self.data = !self.v as u8,
            Op::Bvs => self.data = self.v as u8,
            Op::Bra => self.data = 1,

            // Stack.
            Op::Pha => self.data = self.a,
            Op::Php => self.data = self.p(),
            Op::Phx => self.data = self.x,
            Op::Phy => self.data = self.y,
            Op::Pla => {
                self.a = self.data;
                self.set_nz(self.a);
            }
            Op::Plp => self.set_p(self.data),
            Op::Plx => {
                self.x = self.data;
                self.set_nz(self.x);
            }
            Op::Ply => {
                self.y = self.data;
                self.set_nz(self.y);
            }

            // Undocumented NMOS.
            Op::Slo => {
                self.data = self.asl(self.data);
                self.a |= self.data;
                self.set_nz(self.a);
            }
            Op::Rla => {
                self.data = self.rol(self.data);
                self.a &= self.data;
                self.set_nz(self.a);
            }
            Op::Sre => {
                self.data = self.lsr(self.data);
                self.a ^= self.data;
                self.set_nz(self.a);
            }
            Op::Rra => {
                self.data = self.ror(self.data);
                self.adc_nmos();
            }
            Op::Dcp => {
                self.data = self.data.wrapping_sub(1);
                self.compare(self.a);
            }
            Op::Isb => {
                self.data = self.data.wrapping_add(1);
                self.sbc_nmos();
            }
            Op::Lax => {
                self.a = self.data;
                self.x = self.data;
                self.set_nz(self.a);
            }
            Op::Sax => self.data = self.a & self.x,
            Op::Asr => {
                self.a &= self.data;
                self.a = self.lsr(self.a);
            }
            Op::Arr => self.arr(),
            Op::Ane => {
                self.a = (self.a | self.xaa_magic) & self.x & self.data;
                self.set_nz(self.a);
            }
            Op::Lxa => {
                self.a = (self.a | self.xaa_magic) & self.data;
                self.x = self.a;
                self.set_nz(self.a);
            }
            Op::Sbx => {
                let lhs = self.a & self.x;
                self.x = lhs.wrapping_sub(self.data);
                self.compare(lhs);
            }
            Op::Sha => self.data = self.a & self.x & self.shx_mask(),
            Op::Shx => self.data = self.x & self.shx_mask(),
            Op::Shy => self.data = self.y & self.shx_mask(),
            Op::Shs => {
                self.s = self.a & self.x;
                self.data = self.a & self.x & self.shx_mask();
            }
            Op::Anc => {
                self.a &= self.data;
                self.set_nz(self.a);
                self.c = self.n;
            }
            Op::Lds => {
                self.s &= self.data;
                self.a = self.s;
                self.x = self.s;
                self.set_nz(self.a);
            }

            // Rockwell.
            Op::Rmb => self.data &= !self.opcode_bit(),
            Op::Smb => self.data |= self.opcode_bit(),
            Op::Bbr => self.data = !self.data & self.opcode_bit(),
            Op::Bbs => self.data &= self.opcode_bit(),
        }
    }
}

// Instruction info

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum M6502AddressingMode {
    Imp,
    Acc,
    Imm,
    Rel,
    Zpg,
    Zpx,
    Zpy,
    Inx,
    Iny,
    Abs,
    Abx,
    Aby,
    Ind,
    Inz,
    Indx,
    ZpgRelRockwell,
}

#[derive(Clone, Copy, Debug)]
pub struct M6502InstructionInfo {
    pub mnemonic: &'static str,
    pub mode: M6502AddressingMode,
    /// Length in bytes, including the opcode.
    pub length: usize,
    pub undocumented: bool,
}
