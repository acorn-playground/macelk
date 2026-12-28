//! Hand-written per-cycle sequences that don't fit the generator's model.
//!
//! A port of b2's 6502.c (Copyright (C) Tom Seddon, GPLv3). Each case runs phase 2 of one cycle and phase 1 of the next.

use super::m6502::{BusAccess, M6502};
use super::m6502_generated::State;

impl M6502 {
    #[inline(always)]
    fn set_adh(&mut self) {
        self.ad = (self.ad & 0x00FF) | (self.dbus as u16) << 8;
    }

    #[inline(always)]
    fn set_adl(&mut self) {
        self.ad = (self.ad & 0xFF00) | self.dbus as u16;
    }

    /// True if adding `index` to `ad` crosses a page.
    #[inline(always)]
    fn page_crossed(&self, index: u8) -> bool {
        self.ad.wrapping_add(index as u16) & 0xFF00 != self.ad & 0xFF00
    }

    pub(super) fn tick_special(&mut self) {
        match self.state {
            // Branches
            State::Branch_0 => {
                self.check_for_interrupts();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::Branch_1;
            }

            State::Branch_1 => {
                self.set_adl();
                self.execute(self.op);
                if self.data == 0 {
                    // Not taken.
                    self.next_instruction();
                    return;
                }
                self.ad = self.pc.wrapping_add(self.ad as i8 as u16);
                self.abus = self.pc;
                self.access = BusAccess::Instruction;
                self.state = State::Branch_2;
            }

            State::Branch_2 => {
                if self.ad & 0xFF00 == self.pc & 0xFF00 {
                    // Taken, same page. Interrupts aren't checked, so an IRQ
                    // arriving now waits for one more instruction.
                    self.pc = self.ad;
                    self.next_instruction();
                    return;
                }
                self.abus = (self.pc & 0xFF00) | (self.ad & 0x00FF);
                self.access = BusAccess::Instruction;
                self.state = State::Branch_3;
                // Penultimate cycle of a page-crossing branch. (b2 checks in
                // Branch_3, a cycle late; perfect6502 agrees with this.)
                self.check_for_interrupts();
            }

            State::Branch_3 => {
                self.pc = self.ad;
                self.next_instruction();
            }

            // BBR/BBS (Rockwell)
            State::Branch_ZPG_REL_ROCKWELL_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::Branch_ZPG_REL_ROCKWELL_1;
            }

            State::Branch_ZPG_REL_ROCKWELL_1 => {
                self.abus = self.dbus as u16;
                self.ia = self.dbus as u16;
                self.access = BusAccess::Data;
                self.state = State::Branch_ZPG_REL_ROCKWELL_2;
            }

            State::Branch_ZPG_REL_ROCKWELL_2 => {
                self.data = self.dbus;
                self.access = BusAccess::Dummy;
                self.state = State::Branch_ZPG_REL_ROCKWELL_3;
            }

            State::Branch_ZPG_REL_ROCKWELL_3 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::Branch_1;
            }

            // CMOS indexed reads
            State::R_ABX_CMOS_0 | State::R_ABY_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = if self.state == State::R_ABX_CMOS_0 { State::R_ABX_CMOS_1 } else { State::R_ABY_CMOS_1 };
            }

            State::R_ABX_CMOS_1 | State::R_ABY_CMOS_1 => {
                self.set_adl();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = if self.state == State::R_ABX_CMOS_1 { State::R_ABX_CMOS_2 } else { State::R_ABY_CMOS_2 };
            }

            State::R_ABX_CMOS_2 | State::R_ABY_CMOS_2 => {
                self.set_adh();
                let is_x = self.state == State::R_ABX_CMOS_2;
                let index = if is_x { self.x } else { self.y };
                if self.page_crossed(index) {
                    // Dummy read of the last operand byte.
                    self.access = BusAccess::Dummy;
                    self.state = if is_x { State::R_ABX_CMOS_3_AC1 } else { State::R_ABY_CMOS_3_AC1 };
                } else {
                    self.abus = self.ad.wrapping_add(index as u16);
                    self.access = BusAccess::Data;
                    self.state = if is_x { State::R_ABX_CMOS_3_AC0 } else { State::R_ABY_CMOS_3_AC0 };
                    self.check_for_interrupts();
                }
            }

            State::R_ABX_CMOS_3_AC0 | State::R_ABY_CMOS_3_AC0 | State::R_ABX_CMOS_4_AC1 | State::R_ABY_CMOS_4_AC1 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.next_instruction();
            }

            State::R_ABX_CMOS_3_AC1 | State::R_ABY_CMOS_3_AC1 => {
                let is_x = self.state == State::R_ABX_CMOS_3_AC1;
                let index = if is_x { self.x } else { self.y };
                self.abus = self.ad.wrapping_add(index as u16);
                self.access = BusAccess::Data;
                self.state = if is_x { State::R_ABX_CMOS_4_AC1 } else { State::R_ABY_CMOS_4_AC1 };
                self.check_for_interrupts();
            }

            // CMOS INC/DEC abs,X (always 7 cycles)
            State::RMW_ABX_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::RMW_ABX_CMOS_1;
            }

            State::RMW_ABX_CMOS_1 => {
                self.set_adl();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::RMW_ABX_CMOS_2;
            }

            State::RMW_ABX_CMOS_2 => {
                self.set_adh();
                if !self.page_crossed(self.x) {
                    self.abus = self.ad.wrapping_add(self.x as u16);
                }
                self.access = BusAccess::Dummy;
                self.state = State::RMW_ABX_CMOS_3;
            }

            State::RMW_ABX_CMOS_3 => {
                self.abus = self.ad.wrapping_add(self.x as u16);
                self.access = BusAccess::Dummy;
                self.state = State::RMW_ABX_CMOS_4;
            }

            State::RMW_ABX_CMOS_4 => {
                self.access = BusAccess::Data;
                self.state = State::RMW_ABX_CMOS_5;
            }

            State::RMW_ABX_CMOS_5 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.dbus = self.data;
                self.access = BusAccess::Write;
                self.state = State::RMW_ABX_CMOS_6;
                self.check_for_interrupts();
            }

            State::RMW_ABX_CMOS_6 => {
                self.next_instruction();
            }

            // CMOS shifts abs,X (1 cycle shorter without a page crossing)
            State::RMW_ABX2_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::RMW_ABX2_CMOS_1;
            }

            State::RMW_ABX2_CMOS_1 => {
                self.set_adl();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::RMW_ABX2_CMOS_2;
            }

            State::RMW_ABX2_CMOS_2 => {
                self.set_adh();
                self.access = BusAccess::Dummy;
                if !self.page_crossed(self.x) {
                    self.abus = self.ad.wrapping_add(self.x as u16);
                    self.state = State::RMW_ABX2_CMOS_3_AC0;
                } else {
                    self.state = State::RMW_ABX2_CMOS_3_AC1;
                }
            }

            State::RMW_ABX2_CMOS_3_AC0 => {
                self.access = BusAccess::Data;
                self.state = State::RMW_ABX2_CMOS_4_AC0;
            }

            State::RMW_ABX2_CMOS_4_AC0 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.check_for_interrupts();
                self.dbus = self.data;
                self.access = BusAccess::Write;
                self.state = State::RMW_ABX2_CMOS_5_AC0;
            }

            State::RMW_ABX2_CMOS_5_AC0 | State::RMW_ABX2_CMOS_6_AC1 => {
                self.next_instruction();
            }

            State::RMW_ABX2_CMOS_3_AC1 => {
                self.abus = self.ad.wrapping_add(self.x as u16);
                self.access = BusAccess::Dummy;
                self.state = State::RMW_ABX2_CMOS_4_AC1;
            }

            State::RMW_ABX2_CMOS_4_AC1 => {
                self.access = BusAccess::Data;
                self.state = State::RMW_ABX2_CMOS_5_AC1;
            }

            State::RMW_ABX2_CMOS_5_AC1 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.dbus = self.data;
                self.access = BusAccess::Write;
                self.state = State::RMW_ABX2_CMOS_6_AC1;
                self.check_for_interrupts();
            }

            // CMOS indexed writes
            State::W_ABX_CMOS_0 | State::W_ABY_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = if self.state == State::W_ABX_CMOS_0 { State::W_ABX_CMOS_1 } else { State::W_ABY_CMOS_1 };
            }

            State::W_ABX_CMOS_1 | State::W_ABY_CMOS_1 => {
                self.set_adl();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = if self.state == State::W_ABX_CMOS_1 { State::W_ABX_CMOS_2 } else { State::W_ABY_CMOS_2 };
            }

            State::W_ABX_CMOS_2 | State::W_ABY_CMOS_2 => {
                self.set_adh();
                let is_x = self.state == State::W_ABX_CMOS_2;
                let index = if is_x { self.x } else { self.y };
                if !self.page_crossed(index) {
                    self.abus = self.ad.wrapping_add(index as u16);
                }
                self.access = BusAccess::Dummy;
                self.state = if is_x { State::W_ABX_CMOS_3 } else { State::W_ABY_CMOS_3 };
            }

            State::W_ABX_CMOS_3 | State::W_ABY_CMOS_3 => {
                self.execute(self.op);
                let is_x = self.state == State::W_ABX_CMOS_3;
                let index = if is_x { self.x } else { self.y };
                self.abus = self.ad.wrapping_add(index as u16);
                self.dbus = self.data;
                self.access = BusAccess::Write;
                self.state = if is_x { State::W_ABX_CMOS_4 } else { State::W_ABY_CMOS_4 };
                self.check_for_interrupts();
            }

            State::W_ABX_CMOS_4 | State::W_ABY_CMOS_4 => {
                self.next_instruction();
            }

            // CMOS ADC/SBC abs,X / abs,Y (extra cycle in decimal mode)
            State::R_ABX_BCD_CMOS_0 | State::R_ABY_BCD_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = if self.state == State::R_ABX_BCD_CMOS_0 {
                    State::R_ABX_BCD_CMOS_1
                } else {
                    State::R_ABY_BCD_CMOS_1
                };
            }

            State::R_ABX_BCD_CMOS_1 | State::R_ABY_BCD_CMOS_1 => {
                self.set_adl();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                if self.state == State::R_ABX_BCD_CMOS_1 {
                    self.state = if self.d { State::R_ABX_BCD_CMOS_2_D1 } else { State::R_ABX_BCD_CMOS_2_D0 };
                } else {
                    self.state = if self.d { State::R_ABY_BCD_CMOS_2_D1 } else { State::R_ABY_BCD_CMOS_2_D0 };
                }
            }

            // Binary mode.
            State::R_ABX_BCD_CMOS_2_D0 | State::R_ABY_BCD_CMOS_2_D0 => {
                self.set_adh();
                let is_x = self.state == State::R_ABX_BCD_CMOS_2_D0;
                let index = if is_x { self.x } else { self.y };
                if self.page_crossed(index) {
                    self.access = BusAccess::Dummy;
                    self.state = if is_x { State::R_ABX_BCD_CMOS_3_D0_AC1 } else { State::R_ABY_BCD_CMOS_3_D0_AC1 };
                } else {
                    // No carry - penultimate cycle.
                    self.check_for_interrupts();
                    self.abus = self.ad.wrapping_add(index as u16);
                    self.access = BusAccess::Data;
                    self.state = if is_x { State::R_ABX_BCD_CMOS_3_D0_AC0 } else { State::R_ABY_BCD_CMOS_3_D0_AC0 };
                }
            }

            State::R_ABX_BCD_CMOS_3_D0_AC1 | State::R_ABY_BCD_CMOS_3_D0_AC1 => {
                let is_x = self.state == State::R_ABX_BCD_CMOS_3_D0_AC1;
                let index = if is_x { self.x } else { self.y };
                self.abus = self.ad.wrapping_add(index as u16);
                self.access = BusAccess::Data;
                self.state = if is_x { State::R_ABX_BCD_CMOS_4_D0_AC1 } else { State::R_ABY_BCD_CMOS_4_D0_AC1 };
                self.check_for_interrupts();
            }

            State::R_ABX_BCD_CMOS_3_D0_AC0
            | State::R_ABY_BCD_CMOS_3_D0_AC0
            | State::R_ABX_BCD_CMOS_4_D0_AC1
            | State::R_ABY_BCD_CMOS_4_D0_AC1 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.next_instruction();
            }

            // Decimal mode.
            State::R_ABX_BCD_CMOS_2_D1 | State::R_ABY_BCD_CMOS_2_D1 => {
                self.set_adh();
                let is_x = self.state == State::R_ABX_BCD_CMOS_2_D1;
                let index = if is_x { self.x } else { self.y };
                if self.page_crossed(index) {
                    self.access = BusAccess::Dummy;
                    self.state = if is_x { State::R_ABX_BCD_CMOS_3_D1_AC1 } else { State::R_ABY_BCD_CMOS_3_D1_AC1 };
                } else {
                    self.abus = self.ad.wrapping_add(index as u16);
                    self.access = BusAccess::Data;
                    self.state = if is_x { State::R_ABX_BCD_CMOS_3_D1_AC0 } else { State::R_ABY_BCD_CMOS_3_D1_AC0 };
                }
            }

            State::R_ABX_BCD_CMOS_3_D1_AC1 | State::R_ABY_BCD_CMOS_3_D1_AC1 => {
                let is_x = self.state == State::R_ABX_BCD_CMOS_3_D1_AC1;
                let index = if is_x { self.x } else { self.y };
                self.abus = self.ad.wrapping_add(index as u16);
                self.check_for_interrupts();
                self.access = BusAccess::Data;
                self.state = if is_x { State::R_ABX_BCD_CMOS_4_D1_AC1 } else { State::R_ABY_BCD_CMOS_4_D1_AC1 };
            }

            State::R_ABX_BCD_CMOS_3_D1_AC0 | State::R_ABY_BCD_CMOS_3_D1_AC0 => {
                self.data = self.dbus;
                // Dummy read of the next opcode.
                self.abus = self.pc;
                self.access = BusAccess::Dummy;
                self.check_for_interrupts();
                self.state = if self.state == State::R_ABX_BCD_CMOS_3_D1_AC0 {
                    State::R_ABX_BCD_CMOS_4_D1_AC0
                } else {
                    State::R_ABY_BCD_CMOS_4_D1_AC0
                };
            }

            State::R_ABX_BCD_CMOS_4_D1_AC1 | State::R_ABY_BCD_CMOS_4_D1_AC1 => {
                self.data = self.dbus;
                self.abus = self.pc;
                self.access = BusAccess::Dummy;
                self.check_for_interrupts();
                self.state = if self.state == State::R_ABX_BCD_CMOS_4_D1_AC1 {
                    State::R_ABX_BCD_CMOS_5_D1_AC1
                } else {
                    State::R_ABY_BCD_CMOS_5_D1_AC1
                };
            }

            State::R_ABX_BCD_CMOS_4_D1_AC0
            | State::R_ABY_BCD_CMOS_4_D1_AC0
            | State::R_ABX_BCD_CMOS_5_D1_AC1
            | State::R_ABY_BCD_CMOS_5_D1_AC1 => {
                self.execute(self.op);
                self.next_instruction();
            }

            // CMOS (zp),Y reads
            State::R_INY_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::R_INY_CMOS_1;
            }

            State::R_INY_CMOS_1 => {
                self.ia = self.dbus as u16;
                self.abus = self.ia;
                self.access = BusAccess::Address;
                self.state = State::R_INY_CMOS_2;
            }

            State::R_INY_CMOS_2 => {
                self.set_adl();
                self.abus = self.ia.wrapping_add(1) & 0xFF;
                self.access = BusAccess::Address;
                self.state = State::R_INY_CMOS_3;
            }

            State::R_INY_CMOS_3 => {
                self.set_adh();
                if self.page_crossed(self.y) {
                    self.access = BusAccess::Dummy;
                    self.state = State::R_INY_CMOS_4_AC1;
                } else {
                    self.check_for_interrupts();
                    self.abus = self.ad.wrapping_add(self.y as u16);
                    self.access = BusAccess::Data;
                    self.state = State::R_INY_CMOS_4_AC0;
                }
            }

            State::R_INY_CMOS_4_AC0 | State::R_INY_CMOS_5_AC1 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.next_instruction();
            }

            State::R_INY_CMOS_4_AC1 => {
                self.abus = self.ad.wrapping_add(self.y as u16);
                self.check_for_interrupts();
                self.access = BusAccess::Data;
                self.state = State::R_INY_CMOS_5_AC1;
            }

            // CMOS ADC/SBC (zp),Y
            State::R_INY_BCD_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::R_INY_BCD_CMOS_1;
            }

            State::R_INY_BCD_CMOS_1 => {
                self.ia = self.dbus as u16;
                self.abus = self.ia;
                self.access = BusAccess::Address;
                self.state = State::R_INY_BCD_CMOS_2;
            }

            State::R_INY_BCD_CMOS_2 => {
                self.set_adl();
                self.abus = self.ia.wrapping_add(1) & 0xFF;
                self.access = BusAccess::Address;
                self.state = if self.d { State::R_INY_BCD_CMOS_3_D1 } else { State::R_INY_BCD_CMOS_3_D0 };
            }

            // Binary mode.
            State::R_INY_BCD_CMOS_3_D0 => {
                self.set_adh();
                if self.page_crossed(self.y) {
                    self.access = BusAccess::Dummy;
                    self.state = State::R_INY_BCD_CMOS_4_D0_AC1;
                } else {
                    self.check_for_interrupts();
                    self.abus = self.ad.wrapping_add(self.y as u16);
                    self.access = BusAccess::Data;
                    self.state = State::R_INY_BCD_CMOS_4_D0_AC0;
                }
            }

            State::R_INY_BCD_CMOS_4_D0_AC0 | State::R_INY_BCD_CMOS_5_D0_AC1 => {
                self.data = self.dbus;
                self.execute(self.op);
                self.next_instruction();
            }

            State::R_INY_BCD_CMOS_4_D0_AC1 => {
                self.abus = self.ad.wrapping_add(self.y as u16);
                self.check_for_interrupts();
                self.access = BusAccess::Data;
                self.state = State::R_INY_BCD_CMOS_5_D0_AC1;
            }

            // Decimal mode.
            State::R_INY_BCD_CMOS_3_D1 => {
                self.set_adh();
                if self.page_crossed(self.y) {
                    self.access = BusAccess::Dummy;
                    self.state = State::R_INY_BCD_CMOS_4_D1_AC1;
                } else {
                    self.abus = self.ad.wrapping_add(self.y as u16);
                    self.access = BusAccess::Data;
                    self.state = State::R_INY_BCD_CMOS_4_D1_AC0;
                }
            }

            State::R_INY_BCD_CMOS_4_D1_AC0 => {
                self.data = self.dbus;
                self.abus = self.pc;
                self.access = BusAccess::Dummy;
                self.check_for_interrupts();
                self.state = State::R_INY_BCD_CMOS_5_D1_AC0;
            }

            State::R_INY_BCD_CMOS_5_D1_AC0 | State::R_INY_BCD_CMOS_6_D1_AC1 => {
                self.execute(self.op);
                self.next_instruction();
            }

            State::R_INY_BCD_CMOS_4_D1_AC1 => {
                self.abus = self.ad.wrapping_add(self.y as u16);
                self.access = BusAccess::Data;
                self.state = State::R_INY_BCD_CMOS_5_D1_AC1;
            }

            State::R_INY_BCD_CMOS_5_D1_AC1 => {
                self.data = self.dbus;
                self.abus = self.pc;
                self.access = BusAccess::Dummy;
                self.check_for_interrupts();
                self.state = State::R_INY_BCD_CMOS_6_D1_AC1;
            }

            // CMOS (zp),Y writes
            State::W_INY_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::W_INY_CMOS_1;
            }

            State::W_INY_CMOS_1 => {
                self.ia = self.dbus as u16;
                self.abus = self.ia;
                self.access = BusAccess::Address;
                self.state = State::W_INY_CMOS_2;
            }

            State::W_INY_CMOS_2 => {
                self.set_adl();
                self.abus = self.ia.wrapping_add(1) & 0xFF;
                self.access = BusAccess::Address;
                self.state = State::W_INY_CMOS_3;
            }

            State::W_INY_CMOS_3 => {
                self.set_adh();
                self.access = BusAccess::Dummy;
                self.state = State::W_INY_CMOS_4;
            }

            State::W_INY_CMOS_4 => {
                self.abus = self.ad.wrapping_add(self.y as u16);
                self.execute(self.op);
                self.dbus = self.data;
                self.access = BusAccess::Write;
                self.state = State::W_INY_CMOS_5;
                self.check_for_interrupts();
            }

            State::W_INY_CMOS_5 => {
                self.next_instruction();
            }

            // NMOS SHA/SHX/SHY/SHS
            //
            // When the index crosses a page, the high byte of the address is
            // replaced by the value written. (Makes the dp111 timing test pass.)
            State::W_INY_BROKEN_NMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::W_INY_BROKEN_NMOS_1;
            }

            State::W_INY_BROKEN_NMOS_1 => {
                self.ia = self.dbus as u16;
                self.abus = self.ia;
                self.access = BusAccess::Address;
                self.state = State::W_INY_BROKEN_NMOS_2;
            }

            State::W_INY_BROKEN_NMOS_2 => {
                self.set_adl();
                self.abus = (self.abus & 0xFF00) | (self.ia.wrapping_add(1) & 0xFF);
                self.state = State::W_INY_BROKEN_NMOS_3;
            }

            State::W_INY_BROKEN_NMOS_3 => {
                self.set_adh();
                self.abus = (self.ad & 0xFF00) | (self.ad.wrapping_add(self.y as u16) & 0xFF);
                self.access = BusAccess::Dummy;
                self.state = State::W_INY_BROKEN_NMOS_4;
            }

            State::W_INY_BROKEN_NMOS_4 => {
                self.broken_write(self.y);
                self.state = State::W_INY_BROKEN_NMOS_5;
                self.check_for_interrupts();
            }

            State::W_INY_BROKEN_NMOS_5 => {
                self.next_instruction();
            }

            State::W_ABX_BROKEN_NMOS_0 | State::W_ABY_BROKEN_NMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = if self.state == State::W_ABX_BROKEN_NMOS_0 {
                    State::W_ABX_BROKEN_NMOS_1
                } else {
                    State::W_ABY_BROKEN_NMOS_1
                };
            }

            State::W_ABX_BROKEN_NMOS_1 | State::W_ABY_BROKEN_NMOS_1 => {
                self.set_adl();
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.state = if self.state == State::W_ABX_BROKEN_NMOS_1 {
                    State::W_ABX_BROKEN_NMOS_2
                } else {
                    State::W_ABY_BROKEN_NMOS_2
                };
            }

            State::W_ABX_BROKEN_NMOS_2 | State::W_ABY_BROKEN_NMOS_2 => {
                self.set_adh();
                let is_x = self.state == State::W_ABX_BROKEN_NMOS_2;
                let index = if is_x { self.x } else { self.y };
                self.abus = (self.ad & 0xFF00) | (self.ad.wrapping_add(index as u16) & 0xFF);
                self.access = BusAccess::Dummy;
                self.state = if is_x { State::W_ABX_BROKEN_NMOS_3 } else { State::W_ABY_BROKEN_NMOS_3 };
            }

            State::W_ABX_BROKEN_NMOS_3 | State::W_ABY_BROKEN_NMOS_3 => {
                let is_x = self.state == State::W_ABX_BROKEN_NMOS_3;
                let index = if is_x { self.x } else { self.y };
                self.broken_write(index);
                self.state = if is_x { State::W_ABX_BROKEN_NMOS_4 } else { State::W_ABY_BROKEN_NMOS_4 };
                self.check_for_interrupts();
            }

            State::W_ABX_BROKEN_NMOS_4 | State::W_ABY_BROKEN_NMOS_4 => {
                self.next_instruction();
            }

            // HLT/KIL
            //
            // After the operand fetch the address bus goes $FFFF, $FFFE, $FFFE,
            // then stays at $FFFF; interrupts are ignored. (From perfect6502;
            // b2 guesses $FFFF throughout.)
            State::HLT_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::HLT_1;
            }

            State::HLT_1 => {
                self.abus = 0xFFFF;
                self.access = BusAccess::Dummy;
                self.state = State::HLT_2;
            }

            State::HLT_2 => {
                self.abus = 0xFFFE;
                self.access = BusAccess::Dummy;
                self.state = State::HLT_3;
            }

            State::HLT_3 => {
                self.state = State::HLT_4;
            }

            State::HLT_4 => {
                self.abus = 0xFFFF;
                self.access = BusAccess::Dummy;
            }

            // NMOS BRK/IRQ/NMI
            //
            // BRK and interrupts share a sequence. d1x1 is high for BRK; the
            // vector is chosen in T4, so an NMI arriving during BRK or IRQ
            // hijacks it.
            State::Interrupt_0 => {
                self.abus = self.pc;
                self.access = BusAccess::Instruction;
                self.state = State::Interrupt_1;
                if self.d1x1 {
                    // BRK.
                    self.pc = self.pc.wrapping_add(1);
                }
            }

            State::Interrupt_1 => {
                self.data = self.dbus;
                self.push((self.pc >> 8) as u8);
                self.state = State::Interrupt_2;
            }

            State::Interrupt_2 => {
                self.push(self.pc as u8);
                self.state = State::Interrupt_3;
            }

            State::Interrupt_3 => {
                self.push(self.p());
                self.state = State::Interrupt_4;
                // The vector is chosen here, so an NMI must arrive at least a
                // cycle before the vector fetch to hijack a BRK or IRQ. (b2
                // chooses a cycle later; perfect6502 agrees with this.)
                if self.nmi_flags != 0 {
                    self.nmi_vector = true;
                } else {
                    // BRK/IRQ. (With d1x1 low but no obvious source, the CPU
                    // still does an IRQ.)
                    self.nmi_vector = false;
                    if self.d1x1 || self.irq_flags != 0 {
                        self.irq_flags = self.device_irq_flags;
                    }
                }
            }

            State::Interrupt_4 => {
                self.abus = if self.nmi_vector { 0xFFFA } else { 0xFFFE };
                self.i = true;
                self.access = BusAccess::Address;
                self.state = State::Interrupt_5;
                self.d1x1 = true;
            }

            State::Interrupt_5 | State::InterruptCMOS_5 => {
                if self.state == State::Interrupt_5 && self.nmi_flags != 0 {
                    // An NMI edge during the vector fetch (V or V+1) is absorbed
                    // by an NMI sequence. In a BRK/IRQ sequence it survives only
                    // if NMI is still asserted at V+2. (From perfect6502.)
                    self.nmi_flags = 0;
                    self.nmi_recheck = !self.nmi_vector;
                }
                self.pc = (self.pc & 0xFF00) | self.dbus as u16;
                self.abus = self.abus.wrapping_add(1);
                self.access = BusAccess::Address;
                self.state = if self.state == State::Interrupt_5 { State::Interrupt_6 } else { State::InterruptCMOS_6 };
            }

            State::Interrupt_6 | State::InterruptCMOS_6 | State::BRK_CMOS_6 => {
                if self.nmi_recheck {
                    self.nmi_recheck = false;
                    self.nmi_flags |= self.device_nmi_flags;
                }
                self.pc = (self.pc & 0x00FF) | (self.dbus as u16) << 8;
                self.next_instruction();
            }

            // CMOS IRQ/NMI
            //
            // The interrupt type is decided straight away, so one can't turn into
            // another. CMOS BRK is separate.
            State::InterruptCMOS_0 => {
                if self.nmi_flags != 0 {
                    self.data = 1;
                    self.nmi_flags = 0;
                } else if self.irq_flags != 0 {
                    self.data = 0;
                    self.irq_flags = self.device_irq_flags;
                } else {
                    self.data = 1;
                }
                self.d1x1 = true;
                self.abus = self.pc;
                self.access = BusAccess::Instruction;
                self.state = State::InterruptCMOS_1;
            }

            State::InterruptCMOS_1 => {
                self.push((self.pc >> 8) as u8);
                self.state = State::InterruptCMOS_2;
            }

            State::InterruptCMOS_2 => {
                self.push(self.pc as u8);
                self.state = State::InterruptCMOS_3;
            }

            State::InterruptCMOS_3 => {
                self.push(self.p() & !0x10);
                self.state = State::InterruptCMOS_4;
            }

            State::InterruptCMOS_4 => {
                self.abus = if self.data != 0 { 0xFFFA } else { 0xFFFE };
                self.i = true;
                self.d = false;
                self.access = BusAccess::Address;
                self.state = State::InterruptCMOS_5;
            }

            // CMOS BRK
            State::BRK_CMOS_0 => {
                self.abus = self.pc;
                self.pc = self.pc.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::BRK_CMOS_1;
            }

            State::BRK_CMOS_1 => {
                self.data = self.dbus;
                self.push((self.pc >> 8) as u8);
                self.state = State::BRK_CMOS_2;
            }

            State::BRK_CMOS_2 => {
                self.push(self.pc as u8);
                self.state = State::BRK_CMOS_3;
            }

            State::BRK_CMOS_3 => {
                self.push(self.p() | 0x10);
                self.state = State::BRK_CMOS_4;
            }

            State::BRK_CMOS_4 => {
                self.i = true;
                self.d = false;
                self.abus = 0xFFFE;
                self.access = BusAccess::Instruction;
                self.state = State::BRK_CMOS_5;
            }

            State::BRK_CMOS_5 => {
                self.pc = (self.pc & 0xFF00) | self.dbus as u16;
                self.abus = self.abus.wrapping_add(1);
                self.access = BusAccess::Instruction;
                self.state = State::BRK_CMOS_6;
            }

            _ => unreachable!("M6502: no handler for state {:?}", self.state),
        }
    }

    /// Phase 1 of a stack push.
    #[inline(always)]
    fn push(&mut self, value: u8) {
        self.abus = 0x100 | self.s as u16;
        self.s = self.s.wrapping_sub(1);
        self.dbus = value;
        self.access = BusAccess::Write;
    }

    /// The final write of an NMOS SHx instruction.
    #[inline(always)]
    fn broken_write(&mut self, index: u8) {
        self.execute(self.op);
        let target = self.ad.wrapping_add(index as u16);
        self.abus =
            if target & 0xFF00 == self.ad & 0xFF00 { target } else { (self.data as u16) << 8 | (target & 0xFF) };
        self.dbus = self.data;
        self.access = BusAccess::Write;
    }
}
