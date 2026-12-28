//! Tube ULA, the host/parasite interface used by the co-processors.
//!
//! A port of b2's tube.cpp (Copyright (C) Tom Seddon, GPLv3).
//!
//! Four FIFOs pass data between the two sides:
//!
//! - FIFO 1: 24 bytes parasite to host, 1 byte host to parasite. Its status register also shows the control flags.
//! - FIFO 2: 1 byte each way.
//! - FIFO 3: 2 bytes each way in V (2-byte) mode, otherwise 1. Drives the parasite NMI.
//! - FIFO 4: 1 byte each way. Drives the host IRQ and, with FIFO 1, the parasite IRQ.
//!
//! Each side sees the registers at address & 7: status at even addresses, data at odd. Status registers read as bit 7
//! data available, bit 6 not full.
//!
//! Writing a 1-byte latch always overwrites it; only FIFO 1 parasite to host and FIFO 3 drop bytes once full. A data read
//! with nothing waiting returns the latch's old value (FIFOs 1 and 3: the last byte written in the other direction).
//!
//! The machine acts on the P and T control bits after every parasite cycle, so the parasite and the Tube stay in reset
//! for as long as they're set.

use serde::{Deserialize, Serialize};

/// Control flags, written via host register 0.
pub mod status {
    /// Host IRQ from FIFO 4 data.
    pub const Q: u8 = 0x01;
    /// Parasite IRQ from FIFO 1 data.
    pub const I: u8 = 0x02;
    /// Parasite IRQ from FIFO 4 data.
    pub const J: u8 = 0x04;
    /// Parasite NMI from FIFO 3.
    pub const M: u8 = 0x08;
    /// 2-byte FIFO 3.
    pub const V: u8 = 0x10;
    /// Parasite reset.
    pub const P: u8 = 0x20;
    /// Clear all Tube registers.
    pub const T: u8 = 0x40;
    /// Set (1) or clear (0) the flags given in the other bits.
    pub const S: u8 = 0x80;
}

/// FIFO status register bits.
pub mod flag {
    pub const AVAILABLE: u8 = 0x80;
    pub const NOT_FULL: u8 = 0x40;
}

const FIFO1_SIZE: usize = 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tube {
    /// Control flags. Bit 7 keeps whatever the last S=1 write left there; reads mask it off.
    pub status: u8,

    // FIFO 1
    hstatus1: u8,
    pstatus1: u8,
    h2p1: u8,
    p2h1: [u8; FIFO1_SIZE],
    p2h1_write_index: usize,
    p2h1_read_index: usize,
    p2h1_count: usize,

    // FIFO 2
    hstatus2: u8,
    pstatus2: u8,
    h2p2: u8,
    p2h2: u8,

    // FIFO 3
    hstatus3: u8,
    pstatus3: u8,
    p2h3: [u8; 2],
    p2h3_count: usize,
    h2p3: [u8; 2],
    h2p3_count: usize,
    /// Parasite NMI request, before M gates it.
    pnmi: bool,

    // FIFO 4
    hstatus4: u8,
    pstatus4: u8,
    h2p4: u8,
    p2h4: u8,

    #[serde(rename = "lastP2HValue")]
    last_p2h_value: u8,
    #[serde(rename = "lastH2PValue")]
    last_h2p_value: u8,
}

impl Default for Tube {
    fn default() -> Self {
        let mut tube = Tube {
            status: 0,
            hstatus1: 0,
            pstatus1: 0,
            h2p1: 0,
            p2h1: [0; FIFO1_SIZE],
            p2h1_write_index: 0,
            p2h1_read_index: 0,
            p2h1_count: 0,
            hstatus2: 0,
            pstatus2: 0,
            h2p2: 0,
            p2h2: 0,
            hstatus3: 0,
            pstatus3: 0,
            p2h3: [0; 2],
            p2h3_count: 0,
            h2p3: [0; 2],
            h2p3_count: 0,
            pnmi: false,
            hstatus4: 0,
            pstatus4: 0,
            h2p4: 0,
            p2h4: 0,
            last_p2h_value: 0,
            last_h2p_value: 0,
        };
        tube.reset();
        tube
    }
}

impl Tube {
    /// Whether the FIFOs' indexes are ones they could have had. (Check a save state's before using it.)
    pub fn is_valid(&self) -> bool {
        self.p2h1_write_index < FIFO1_SIZE
            && self.p2h1_read_index < FIFO1_SIZE
            && self.p2h1_count <= FIFO1_SIZE
            && self.p2h3_count <= 2
            && self.h2p3_count <= 2
    }

    // Outputs

    #[inline]
    pub fn host_irq(&self) -> bool {
        self.status & status::Q != 0 && self.hstatus4 & flag::AVAILABLE != 0
    }

    #[inline]
    pub fn parasite_irq(&self) -> bool {
        (self.status & status::I != 0 && self.pstatus1 & flag::AVAILABLE != 0)
            || (self.status & status::J != 0 && self.pstatus4 & flag::AVAILABLE != 0)
    }

    /// Level; the parasite CPU takes it edge-triggered.
    #[inline]
    pub fn parasite_nmi(&self) -> bool {
        self.status & status::M != 0 && self.pnmi
    }

    /// P bit: hold the parasite in reset (and in boot mode).
    #[inline]
    pub fn parasite_reset_requested(&self) -> bool {
        self.status & status::P != 0
    }

    /// T bit: hold the Tube in reset (`reset`).
    #[inline]
    pub fn tube_reset_requested(&self) -> bool {
        self.status & status::T != 0
    }

    // Reset

    /// Empties every FIFO. Leaves the control flags alone. FIFO 3 parasite to host is left holding one byte so PRST
    /// doesn't raise an immediate NMI.
    pub fn reset(&mut self) {
        let empty = flag::NOT_FULL;
        self.hstatus1 = empty;
        self.pstatus1 = empty;
        self.p2h1_write_index = 0;
        self.p2h1_read_index = 0;
        self.p2h1_count = 0;

        self.hstatus2 = empty;
        self.pstatus2 = empty;

        self.hstatus3 = flag::NOT_FULL | flag::AVAILABLE;
        self.pstatus3 = 0;
        if self.p2h3_count == 0 {
            self.p2h3[0] = self.last_p2h_value;
        }
        self.p2h3_count = 1;
        self.h2p3_count = 0;
        self.pnmi = false;

        self.hstatus4 = empty;
        self.pstatus4 = empty;
    }

    // Host side (&FEE0-&FEE7)

    pub fn host_read(&mut self, register: u16) -> u8 {
        match register & 7 {
            1 => {
                let value = self.host_peek(1);
                if self.p2h1_count > 0 {
                    self.p2h1_read_index = (self.p2h1_read_index + 1) % FIFO1_SIZE;
                    self.p2h1_count -= 1;
                    self.pstatus1 |= flag::NOT_FULL;
                    if self.p2h1_count == 0 {
                        self.hstatus1 &= !flag::AVAILABLE;
                    }
                }
                value
            }
            3 => {
                read_latch(&mut self.hstatus2, &mut self.pstatus2);
                self.p2h2
            }
            5 => {
                let value = read_fifo3(
                    &mut self.hstatus3,
                    &mut self.pstatus3,
                    &mut self.p2h3,
                    &mut self.p2h3_count,
                    self.last_p2h_value,
                );
                if self.p2h3_count == 0 {
                    self.pnmi = true;
                }
                value
            }
            7 => {
                read_latch(&mut self.hstatus4, &mut self.pstatus4);
                self.p2h4
            }
            _ => self.host_peek(register),
        }
    }

    /// What `host_read` would return, without side effects.
    pub fn host_peek(&self, register: u16) -> u8 {
        match register & 7 {
            0 => self.hstatus1 | (self.status & 0x3F),
            1 if self.p2h1_count > 0 => self.p2h1[self.p2h1_read_index],
            1 => self.last_p2h_value,
            2 => self.hstatus2,
            3 => self.p2h2,
            4 => self.hstatus3,
            5 if self.p2h3_count > 0 => self.p2h3[0],
            5 => self.last_p2h_value,
            6 => self.hstatus4,
            _ => self.p2h4,
        }
    }

    pub fn host_write(&mut self, register: u16, value: u8) {
        match register & 7 {
            0 if value & status::S != 0 => self.status |= value,
            0 => self.status &= !value,
            1 => {
                self.h2p1 = value;
                write_latch(&mut self.hstatus1, &mut self.pstatus1);
            }
            3 => {
                self.h2p2 = value;
                write_latch(&mut self.hstatus2, &mut self.pstatus2);
            }
            5 => {
                let two_byte = self.status & status::V != 0;
                write_fifo3(
                    &mut self.hstatus3,
                    &mut self.pstatus3,
                    &mut self.h2p3,
                    &mut self.h2p3_count,
                    value,
                    two_byte,
                );
                if self.h2p3_count >= if two_byte { 2 } else { 1 } {
                    self.pnmi = true;
                }
            }
            7 => {
                self.h2p4 = value;
                write_latch(&mut self.hstatus4, &mut self.pstatus4);
            }
            _ => return,
        }
        self.last_h2p_value = value;
    }

    // Parasite side (&FEF0-&FEF7)

    pub fn parasite_read(&mut self, register: u16) -> u8 {
        match register & 7 {
            1 => {
                read_latch(&mut self.pstatus1, &mut self.hstatus1);
                self.h2p1
            }
            3 => {
                read_latch(&mut self.pstatus2, &mut self.hstatus2);
                self.h2p2
            }
            5 => {
                let value = read_fifo3(
                    &mut self.pstatus3,
                    &mut self.hstatus3,
                    &mut self.h2p3,
                    &mut self.h2p3_count,
                    self.last_h2p_value,
                );
                if self.h2p3_count == 0 {
                    self.pnmi = false;
                }
                value
            }
            7 => {
                read_latch(&mut self.pstatus4, &mut self.hstatus4);
                self.h2p4
            }
            _ => self.parasite_peek(register),
        }
    }

    /// What `parasite_read` would return, without side effects.
    pub fn parasite_peek(&self, register: u16) -> u8 {
        match register & 7 {
            0 => self.pstatus1 | (self.status & 0x3F),
            1 => self.h2p1,
            2 => self.pstatus2,
            3 => self.h2p2,
            // FIFO 3's available flag shows the NMI request.
            4 => (self.pstatus3 & !flag::AVAILABLE) | if self.pnmi { flag::AVAILABLE } else { 0 },
            5 if self.h2p3_count > 0 => self.h2p3[0],
            5 => self.last_h2p_value,
            6 => self.pstatus4,
            _ => self.h2p4,
        }
    }

    pub fn parasite_write(&mut self, register: u16, value: u8) {
        match register & 7 {
            1 => {
                if self.p2h1_count < FIFO1_SIZE {
                    self.p2h1[self.p2h1_write_index] = value;
                    self.p2h1_write_index = (self.p2h1_write_index + 1) % FIFO1_SIZE;
                    self.p2h1_count += 1;
                    if self.p2h1_count == FIFO1_SIZE {
                        self.pstatus1 &= !flag::NOT_FULL;
                    }
                    self.hstatus1 |= flag::AVAILABLE;
                }
            }
            3 => {
                self.p2h2 = value;
                write_latch(&mut self.pstatus2, &mut self.hstatus2);
            }
            5 => {
                let two_byte = self.status & status::V != 0;
                write_fifo3(
                    &mut self.pstatus3,
                    &mut self.hstatus3,
                    &mut self.p2h3,
                    &mut self.p2h3_count,
                    value,
                    two_byte,
                );
                if !two_byte || self.p2h3_count == 2 {
                    self.pnmi = false;
                }
            }
            7 => {
                self.p2h4 = value;
                write_latch(&mut self.pstatus4, &mut self.hstatus4);
            }
            _ => return,
        }
        self.last_p2h_value = value;
    }
}

fn read_latch(this: &mut u8, other: &mut u8) {
    if *this & flag::AVAILABLE != 0 {
        *this &= !flag::AVAILABLE;
        *other |= flag::NOT_FULL;
    }
}

fn write_latch(this: &mut u8, other: &mut u8) {
    *this &= !flag::NOT_FULL;
    *other |= flag::AVAILABLE;
}

fn read_fifo3(this: &mut u8, other: &mut u8, fifo: &mut [u8; 2], count: &mut usize, dummy: u8) -> u8 {
    let mut value = dummy;
    if *count > 0 {
        value = fifo[0];
        fifo[0] = fifo[1];
        *count -= 1;
    }
    if *count == 0 {
        *this &= !flag::AVAILABLE;
        *other |= flag::NOT_FULL;
    }
    value
}

/// Takes a byte while there's room, even in 1-byte mode.
fn write_fifo3(this: &mut u8, other: &mut u8, fifo: &mut [u8; 2], count: &mut usize, value: u8, two_byte: bool) {
    if *count < 2 {
        fifo[*count] = value;
        *count += 1;
    }
    if !two_byte || *count == 2 {
        write_latch(this, other);
    }
}
