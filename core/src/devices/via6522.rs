//! 6522 VIA.
//!
//! A port of b2's 6522.cpp (Copyright (C) Tom Seddon, GPLv3).
//!
//! The VIA runs from the 1MHz clock, phi1 then phi2:
//!
//! phi2->phi1 (`update_phi2_trailing_edge`): writes complete, timers update (including reload), PB7 goes low due to timer
//! load.
//!
//! phi1->phi2 (`update_phi2_leading_edge`): IRQ output goes low, PB7 toggles due to timer timeout, PB6 sampled for pulse
//! counting.
//!
//! The phase discrepancy between timer writes/updates and the IRQ output is why the initial timeout period is N+1.5
//! cycles.
//!
//! Port pins are inputs pulled high: after each trailing edge, `a.p`/`b.p`, C1 and (input mode) C2 return to 1, and the
//! machine then pulls low whatever its devices are driving.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    /// Output register.
    pub(crate) or: u8,
    pub(crate) ddr: u8,
    /// Pin levels.
    pub p: u8,
    p_latch: u8,
    pub c1: u8,
    old_c1: u8,
    pub c2: u8,
    old_c2: u8,
    pulse: u8,
}

impl Default for Port {
    fn default() -> Self {
        Port { or: 0, ddr: 0, p: 0xFF, p_latch: 0xFF, c1: 0, old_c1: 0, c2: 0, old_c2: 0, pulse: 0 }
    }
}

/// IFR and IER bits.
pub mod irq {
    pub const CA2: u8 = 0x01;
    pub const CA1: u8 = 0x02;
    pub const SR: u8 = 0x04;
    pub const CB2: u8 = 0x08;
    pub const CB1: u8 = 0x10;
    pub const T2: u8 = 0x20;
    pub const T1: u8 = 0x40;
}

/// Cx2 control modes (PCR bits 1-3 / 5-7).
mod cx2 {
    pub const INPUT_NEG_EDGE: u8 = 0;
    pub const INPUT_IND_IRQ_NEG_EDGE: u8 = 1;
    pub const INPUT_POS_EDGE: u8 = 2;
    pub const INPUT_IND_IRQ_POS_EDGE: u8 = 3;
    pub const OUTPUT_HANDSHAKE: u8 = 4;
    pub const OUTPUT_PULSE: u8 = 5;
    pub const OUTPUT_LOW: u8 = 6;
    pub const OUTPUT_HIGH: u8 = 7;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VIA6522 {
    pub a: Port,
    pub b: Port,
    pub ifr: u8,
    pub ier: u8,

    t1ll: u8,
    t1lh: u8,
    t2ll: u8,
    t2lh: u8,
    sr: u8,
    pub(crate) acr: u8,
    pub(crate) pcr: u8,
    pub(crate) t1: u16,
    t1_reload: bool,
    t1_pending: bool,
    t1_timeout: bool,
    pub(crate) t2: u16,
    t2_reload: bool,
    t2_pending: bool,
    t2_timeout: bool,
    t2_count: bool,
    /// T1-driven output value for PB7.
    #[serde(rename = "t1PB7")]
    t1_pb7: u8,
    /// Old port B value, for counting PB6 pulses.
    #[serde(rename = "oldPB")]
    old_pb: u8,
    /// Shifts left before the shift register's interrupt, while it's shifting. (Optional so save states from before it
    /// was emulated load.)
    sr_shifts: Option<u8>,
}

impl Default for VIA6522 {
    fn default() -> Self {
        VIA6522 {
            a: Port::default(),
            b: Port::default(),
            ifr: 0,
            ier: 0,
            t1ll: 250,
            t1lh: 202,
            t2ll: 0,
            t2lh: 0,
            sr: 0,
            acr: 0,
            pcr: 0,
            t1: 0,
            t1_reload: false,
            t1_pending: false,
            t1_timeout: false,
            t2: 0,
            t2_reload: false,
            t2_pending: false,
            t2_timeout: false,
            t2_count: true,
            t1_pb7: 0,
            old_pb: 0,
            sr_shifts: None,
        }
    }
}

impl VIA6522 {
    // ACR/PCR fields

    fn pa_latching(&self) -> bool {
        self.acr & 0x01 != 0
    }
    fn pb_latching(&self) -> bool {
        self.acr & 0x02 != 0
    }
    fn t2_count_pb6(&self) -> bool {
        self.acr & 0x20 != 0
    }
    fn t1_continuous(&self) -> bool {
        self.acr & 0x40 != 0
    }
    fn t1_output_pb7(&self) -> bool {
        self.acr & 0x80 != 0
    }
    /// ACR bits 2-4. Only the modes clocked by phi2 (2, in; 6, out) shift: those under T2 or CB1 aren't emulated.
    fn sr_mode(&self) -> u8 {
        self.acr >> 2 & 7
    }
    fn ca2_mode(&self) -> u8 {
        self.pcr >> 1 & 7
    }
    fn cb2_mode(&self) -> u8 {
        self.pcr >> 5 & 7
    }

    // Register access

    pub fn read(&mut self, register: u16) -> u8 {
        match register & 15 {
            // IRB
            0x0 => {
                let mut value = self.b.or & self.b.ddr;
                value |= (if self.pb_latching() { self.b.p_latch } else { self.b.p }) & !self.b.ddr;
                // IRB reads always seem to reflect the PB7 output value, when active.
                if self.t1_output_pb7() {
                    value = (value & 0x7F) | self.t1_pb7;
                }
                self.clear_port_b_irqs();
                value
            }
            // IRA
            0x1 => {
                self.clear_port_a_irqs();
                self.handshake_a();
                self.read_ira_no_handshake()
            }
            0x2 => self.b.ddr,
            0x3 => self.a.ddr,
            // T1C-L
            0x4 => {
                if !self.t1_timeout {
                    self.ifr &= !irq::T1;
                }
                self.t1 as u8
            }
            0x5 => (self.t1 >> 8) as u8,
            0x6 => self.t1ll,
            0x7 => self.t1lh,
            // T2C-L
            0x8 => {
                if !self.t2_timeout {
                    self.ifr &= !irq::T2;
                }
                self.t2 as u8
            }
            0x9 => (self.t2 >> 8) as u8,
            0xA => {
                self.start_shifting();
                self.sr
            }
            0xB => self.acr,
            0xC => self.pcr,
            // IFR
            0xD => {
                let value = self.ifr & 0x7F;
                if self.ier & value != 0 { value | 0x80 } else { value }
            }
            0xE => self.ier | 0x80,
            // 0xF: IRA, no handshake
            _ => self.read_ira_no_handshake(),
        }
    }

    /// Reads a register with no side effects, for debuggers.
    pub fn peek(&self, register: u16) -> u8 {
        self.clone().read(register)
    }

    pub fn write(&mut self, register: u16, value: u8) {
        match register & 15 {
            // ORB
            0x0 => {
                self.b.or = value;
                self.clear_port_b_irqs();
                match self.cb2_mode() {
                    cx2::OUTPUT_HANDSHAKE => self.b.c2 = 0,
                    cx2::OUTPUT_PULSE => {
                        self.b.c2 = 0;
                        self.b.pulse = 2;
                    }
                    _ => {}
                }
            }
            // ORA
            0x1 => {
                self.clear_port_a_irqs();
                self.handshake_a();
                self.a.or = value;
            }
            0x2 => self.b.ddr = value,
            0x3 => self.a.ddr = value,
            0x4 | 0x6 => self.t1ll = value, // T1L-L
            // T1C-H
            0x5 => {
                if !self.t1_timeout {
                    self.ifr &= !irq::T1;
                }
                self.t1lh = value;
                self.t1_pending = true;
                self.t1_reload = true;
                self.t1_pb7 = 0;
            }
            // T1L-H
            0x7 => {
                // See V.TIMERS. b2's notes say Skirmish needs this.
                if !self.t1_timeout {
                    self.ifr &= !irq::T1;
                }
                self.t1lh = value;
            }
            0x8 => self.t2ll = value,
            // T2C-H
            0x9 => {
                if !self.t2_timeout {
                    self.ifr &= !irq::T2;
                }
                self.t2lh = value;
                self.t2_pending = true;
                self.t2_reload = true;
            }
            0xA => {
                self.sr = value;
                self.start_shifting();
            }
            0xB => {
                self.acr = value;
                if self.sr_mode() == 0 {
                    self.sr_shifts = None;
                }
                if self.t1_timeout && !self.t1_continuous() {
                    self.t1_pending = false;
                }
            }
            0xC => self.pcr = value,
            0xD => {
                // A timer flag set this cycle survives an IFR write, as with T1C-L reads. (b2 lacks this; jsbeeb has it,
                // and VIA.I2 shows a real BBC does too.)
                let mut clear = value;
                if self.t1_timeout {
                    clear &= !irq::T1;
                }
                if self.t2_timeout {
                    clear &= !irq::T2;
                }
                self.ifr &= !clear;
            }
            0xE if value & 0x80 != 0 => self.ier |= value,
            0xE => self.ier &= !value,
            // 0xF: ORA, no handshake
            _ => self.a.or = value,
        }
    }

    /// Reading or writing SR clears its interrupt and starts eight shifts. (NFS uses this as a software interrupt: mode
    /// 2, then a read, to run a remote JSR from the IRQ handler.)
    fn start_shifting(&mut self) {
        self.ifr &= !irq::SR;
        if self.sr_mode() != 0 {
            self.sr_shifts = Some(8);
        }
    }

    fn read_ira_no_handshake(&self) -> u8 {
        if self.pa_latching() { self.a.p_latch } else { self.a.p }
    }

    fn clear_port_a_irqs(&mut self) {
        self.ifr &= !irq::CA1;
        // In the independent interrupt input modes, IRA/ORA access doesn't clear CA2. (b2 has this inverted for port A;
        // the datasheet and jsbeeb agree with this.)
        if self.ca2_mode() & 5 != 1 {
            self.ifr &= !irq::CA2;
        }
    }

    fn clear_port_b_irqs(&mut self) {
        self.ifr &= !irq::CB1;
        if self.cb2_mode() & 5 != 1 {
            self.ifr &= !irq::CB2;
        }
    }

    fn handshake_a(&mut self) {
        match self.ca2_mode() {
            cx2::OUTPUT_HANDSHAKE => self.a.c2 = 0,
            cx2::OUTPUT_PULSE => {
                self.a.c2 = 0;
                self.a.pulse = 2;
            }
            _ => {}
        }
    }

    // Clock

    /// Returns non-zero if the VIA is asserting IRQ.
    #[inline]
    pub fn update_phi2_leading_edge(&mut self) -> u8 {
        if self.t1_timeout {
            self.t1_pending = self.t1_continuous();
            self.ifr |= irq::T1;
            self.t1_pb7 ^= 0x80;
        }
        if self.t2_timeout {
            self.t2_pending = false;
            self.ifr |= irq::T2;
        }
        if self.t2_count_pb6() {
            self.t2_count = self.old_pb & 0x40 & !(self.b.p & 0x40) != 0;
            self.old_pb = self.b.p;
        } else {
            self.t2_count = true;
        }
        self.ier & self.ifr & 0x7F
    }

    /// Returns non-zero if the VIA is asserting IRQ.
    #[inline]
    pub fn update_phi2_trailing_edge(&mut self) -> u8 {
        let (pa_latching, pb_latching) = (self.pa_latching(), self.pb_latching());
        let irq_a = Self::tick_control(&mut self.a, pa_latching, self.pcr, irq::CA2);
        let irq_b = Self::tick_control(&mut self.b, pb_latching, self.pcr >> 4, irq::CB2);
        self.ifr |= irq_a | irq_b;

        self.t1_timeout = false;
        if self.t1_reload {
            self.t1 = u16::from_le_bytes([self.t1ll, self.t1lh]);
            self.t1_reload = false;
        } else {
            self.t1 = self.t1.wrapping_sub(1);
            self.t1_reload = self.t1 == 0xFFFF;
            self.t1_timeout = self.t1_pending && self.t1_reload;
        }

        if let Some(shifts) = self.sr_shifts
            && self.sr_mode() & 3 == 2
        {
            // A bit a cycle: in from CB2, or out (round, as CB2's not driven here).
            let bit = if self.sr_mode() & 4 == 0 { (self.b.c2 != 0) as u8 } else { self.sr >> 7 };
            self.sr = self.sr << 1 | bit;
            if shifts == 1 {
                self.sr_shifts = None;
                self.ifr |= irq::SR;
            } else {
                self.sr_shifts = Some(shifts - 1);
            }
        }

        self.t2_timeout = false;
        if self.t2_reload {
            self.t2 = u16::from_le_bytes([self.t2ll, self.t2lh]);
            self.t2_reload = false;
        } else if self.t2_count {
            self.t2 = self.t2.wrapping_sub(1);
            self.t2_timeout = self.t2_pending && self.t2 == 0xFFFF;
        }

        self.ier & self.ifr & 0x7F
    }

    /// Returns the IFR bits to set.
    #[inline(always)]
    fn tick_control(port: &mut Port, latching: bool, pcr_bits: u8, cx2_mask: u8) -> u8 {
        let mut ifr = 0;
        // Cx1: active edge set by PCR bit 0.
        let old_c1 = port.old_c1;
        port.old_c1 = port.c1;
        let code = (port.c1 | old_c1 << 1 | pcr_bits << 2) & 7;
        if code == 2 || code == 5 {
            // cx2_mask << 1 is the mask for Cx1.
            ifr |= cx2_mask << 1;
            if latching {
                port.p_latch = port.p;
            }
        }

        // Cx2.
        let old_c2 = port.old_c2;
        port.old_c2 = port.c2;
        match pcr_bits >> 1 & 7 {
            cx2::INPUT_IND_IRQ_NEG_EDGE | cx2::INPUT_NEG_EDGE => {
                if old_c2 != 0 && port.c2 == 0 {
                    ifr |= cx2_mask;
                }
                port.c2 = 1;
            }
            cx2::INPUT_IND_IRQ_POS_EDGE | cx2::INPUT_POS_EDGE => {
                if old_c2 == 0 && port.c2 != 0 {
                    ifr |= cx2_mask;
                }
                port.c2 = 1;
            }
            cx2::OUTPUT_PULSE => {
                if port.pulse > 0 {
                    port.pulse -= 1;
                    if port.pulse == 0 {
                        port.c2 = 1;
                    }
                }
            }
            cx2::OUTPUT_HIGH => port.c2 = 1,
            cx2::OUTPUT_LOW => port.c2 = 0,
            // output handshake
            _ => {
                if port.c1 == 0 {
                    // Data taken -> not data ready.
                    port.c2 = 1;
                }
            }
        }

        // Cx1 is always an input.
        port.c1 = 1;
        port.p = !port.ddr | (port.or & port.ddr);
        ifr
    }
}
