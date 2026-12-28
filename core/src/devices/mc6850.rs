//! 6850 ACIA (serial and cassette).
//!
//! After b2's MC6850.cpp (Copyright (C) Tom Seddon, GPLv3), with the receiver and status flags brought closer to the
//! Motorola datasheet:
//!
//! - At divide by 16 or 64 the receiver hunts for the start bit's leading edge on every clock, checks it at mid-bit and
//!   samples each bit at its middle (b2 samples on a fixed /16 grid). It checks only the first stop bit.
//! - An overrun shows once the good character before it has been read: that read leaves RDRF set and sets OVRN; the next
//!   read clears both.
//! - DCD going high latches the DCD flag and, with RIE, interrupts; reading the data register clears both (jsbeeb found
//!   the status read the datasheet also asks for doesn't matter on a real machine). High DCD holds the receiver idle.
//! - The transmit interrupt follows TDRE, which a high CTS inhibits.
//!
//! Master reset (CR1:0 = 11) holds both halves in reset and reads as just the DCD and CTS inputs.
//!
//! The serial ULA supplies the receive and transmit clocks (`clock_receive`, `clock_transmit`) and the DCD and CTS
//! inputs.

use serde::{Deserialize, Serialize};

use crate::state::raw_enum::raw_enum;

pub mod status {
    pub const RDRF: u8 = 0x01;
    pub const TDRE: u8 = 0x02;
    pub const DCD: u8 = 0x04;
    pub const CTS: u8 = 0x08;
    pub const FE: u8 = 0x10;
    pub const OVRN: u8 = 0x20;
    pub const PE: u8 = 0x40;
    pub const IRQ: u8 = 0x80;
}

raw_enum! {
    pub enum Parity: u8 { None = 0, Even = 1, Odd = 2 }
}

raw_enum! {
    pub enum ShiftState: u8 { Idle = 0, StartBit = 1, DataBits = 2, ParityBit = 3, StopBits = 4 }
}

#[derive(Clone, Copy)]
pub struct WordFormat {
    pub bits: u8,
    pub parity: Parity,
    pub stop_bits: u8,
}

const fn format(bits: u8, parity: Parity, stop_bits: u8) -> WordFormat {
    WordFormat { bits, parity, stop_bits }
}

/// By word select (CR4-2): data bits, parity, stop bits.
const WORD_FORMATS: [WordFormat; 8] = [
    format(7, Parity::Even, 2),
    format(7, Parity::Odd, 2),
    format(7, Parity::Even, 1),
    format(7, Parity::Odd, 1),
    format(8, Parity::None, 2),
    format(8, Parity::None, 1),
    format(8, Parity::Even, 1),
    format(8, Parity::Odd, 1),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MC6850 {
    control: u8,
    irq: bool,
    dcd: bool,
    cts: bool,

    rdr: u8,
    tdr: u8,
    tdr_empty: bool,
    rdrf: bool,
    framing_error: bool,
    parity_error: bool,
    overrun: bool,
    /// A character was lost; shows as OVRN after the next data read.
    overrun_pending: bool,
    /// DCD went high since the data register was last read.
    dcd_latched: bool,

    rx_state: ShiftState,
    /// Receive clocks into the current bit.
    rx_count: u8,
    rx_bit: u8,
    rx_data: u8,
    rx_parity: u8,
    rx_parity_error: bool,

    tx_state: ShiftState,
    tx_count: u8,
    tx_bit: u8,
    tx_data: u8,
    tx_parity: u8,
    txd: bool,
}

impl Default for MC6850 {
    fn default() -> Self {
        MC6850 {
            control: 0,
            irq: false,
            dcd: false,
            cts: false,
            rdr: 0,
            tdr: 0,
            tdr_empty: true,
            rdrf: false,
            framing_error: false,
            parity_error: false,
            overrun: false,
            overrun_pending: false,
            dcd_latched: false,
            rx_state: ShiftState::Idle,
            rx_count: 0,
            rx_bit: 0,
            rx_data: 0,
            rx_parity: 0,
            rx_parity_error: false,
            tx_state: ShiftState::Idle,
            tx_count: 0,
            tx_bit: 0,
            tx_data: 0,
            tx_parity: 0,
            txd: true,
        }
    }
}

impl MC6850 {
    pub fn control(&self) -> u8 {
        self.control
    }
    /// IRQ output.
    #[inline]
    pub fn irq(&self) -> bool {
        self.irq
    }
    /// DCD input (high: no carrier).
    pub fn dcd(&self) -> bool {
        self.dcd
    }
    /// CTS input (high: not clear to send).
    pub fn cts(&self) -> bool {
        self.cts
    }
    /// TxD output.
    pub fn txd(&self) -> bool {
        self.txd
    }

    fn in_reset(&self) -> bool {
        self.control & 3 == 3
    }
    /// Receive/transmit clocks per bit.
    pub fn divide(&self) -> u8 {
        match self.control & 3 {
            0 => 1,
            1 => 16,
            _ => 64,
        }
    }
    pub fn format(&self) -> WordFormat {
        WORD_FORMATS[(self.control >> 2 & 7) as usize]
    }
    fn transmit_irq_enabled(&self) -> bool {
        self.control & 0x60 == 0x20
    }
    fn receive_irq_enabled(&self) -> bool {
        self.control & 0x80 != 0
    }
    /// RTS output asserted (low): all but transmitter control 10.
    pub fn rts(&self) -> bool {
        self.control & 0x60 != 0x40
    }

    /// Needs its clocks: something is being sent or received.
    pub fn is_busy(&self) -> bool {
        self.rx_state != ShiftState::Idle || self.tx_state != ShiftState::Idle || !self.tdr_empty
    }

    // Registers

    /// Reads the status (even address) or data (odd) register.
    pub fn read(&mut self, address: u16) -> u8 {
        if address & 1 == 0 {
            return self.status();
        }
        // The read the overrun waited for shows it, leaving RDRF set; the one after clears both.
        if self.overrun_pending {
            self.overrun_pending = false;
            self.overrun = true;
        } else {
            self.overrun = false;
            self.rdrf = false;
        }
        self.dcd_latched = false;
        self.update_irq();
        self.rdr
    }

    /// Reads a register without side effects.
    pub fn peek(&self, address: u16) -> u8 {
        if address & 1 == 0 { self.status() } else { self.rdr }
    }

    /// Writes the control (even address) or transmit data (odd) register.
    pub fn write(&mut self, address: u16, value: u8) {
        if address & 1 == 0 {
            self.control = value;
            if self.in_reset() {
                self.reset();
            }
        } else {
            self.tdr = value;
            self.tdr_empty = false;
        }
        self.update_irq();
    }

    pub fn status(&self) -> u8 {
        let flag = |on: bool, bit: u8| if on { bit } else { 0 };
        let inputs = flag(self.dcd, status::DCD) | flag(self.cts, status::CTS);
        if self.in_reset() {
            return inputs;
        }
        inputs
            | flag(self.rdrf, status::RDRF)
            | flag(self.tdr_empty && !self.cts, status::TDRE)
            | flag(self.dcd_latched, status::DCD)
            | flag(self.framing_error, status::FE)
            | flag(self.overrun, status::OVRN)
            | flag(self.parity_error, status::PE)
            | flag(self.irq, status::IRQ)
    }

    fn reset(&mut self) {
        self.rx_state = ShiftState::Idle;
        self.tx_state = ShiftState::Idle;
        self.txd = true;
        self.tdr_empty = true;
        self.rdrf = false;
        self.framing_error = false;
        self.parity_error = false;
        self.overrun = false;
        self.overrun_pending = false;
        self.dcd_latched = false;
    }

    fn update_irq(&mut self) {
        let rx = self.receive_irq_enabled() && (self.rdrf || self.overrun || self.dcd_latched);
        let tx = self.transmit_irq_enabled() && self.tdr_empty && !self.cts;
        self.irq = !self.in_reset() && (rx || tx);
    }

    // Inputs

    pub fn set_dcd(&mut self, high: bool) {
        if high && !self.dcd && !self.in_reset() {
            self.dcd_latched = true;
        }
        self.dcd = high;
        if high {
            // DCD high inhibits and initialises the receiver.
            self.rx_state = ShiftState::Idle;
        }
        self.update_irq();
    }

    pub fn set_cts(&mut self, high: bool) {
        self.cts = high;
        self.update_irq();
    }

    // Clocks

    /// One receive clock, with `rxd` on the RxD input.
    pub fn clock_receive(&mut self, rxd: bool) {
        if self.in_reset() || self.dcd {
            return;
        }
        let divide = self.divide();
        match self.rx_state {
            ShiftState::Idle => {
                if rxd {
                    return;
                }
                self.rx_data = 0;
                self.rx_parity = 0;
                self.rx_bit = 0;
                self.rx_count = 0;
                self.rx_parity_error = false;
                // (Divide by 1 is externally synchronised: this clock samples the start bit.)
                self.rx_state = if divide == 1 { ShiftState::DataBits } else { ShiftState::StartBit };
            }
            ShiftState::StartBit => {
                self.rx_count += 1;
                if self.rx_count >= divide / 2 {
                    // Mid start bit; a high here was a glitch.
                    self.rx_count = 0;
                    self.rx_state = if rxd { ShiftState::Idle } else { ShiftState::DataBits };
                }
            }
            ShiftState::DataBits | ShiftState::ParityBit | ShiftState::StopBits => {
                self.rx_count += 1;
                if self.rx_count >= divide {
                    self.rx_count = 0;
                    self.sample_bit(rxd);
                }
            }
        }
    }

    fn sample_bit(&mut self, rxd: bool) {
        let format = self.format();
        match self.rx_state {
            ShiftState::DataBits => {
                if rxd {
                    self.rx_data |= 1 << self.rx_bit;
                    self.rx_parity ^= 1;
                }
                self.rx_bit += 1;
                if self.rx_bit == format.bits {
                    self.rx_state =
                        if format.parity == Parity::None { ShiftState::StopBits } else { ShiftState::ParityBit };
                }
            }
            ShiftState::ParityBit => {
                self.rx_parity ^= rxd as u8;
                // Even parity: an even number of ones, parity bit included.
                self.rx_parity_error = self.rx_parity != (format.parity == Parity::Odd) as u8;
                self.rx_state = ShiftState::StopBits;
            }
            ShiftState::StopBits => {
                self.rx_state = ShiftState::Idle;
                if self.rdrf {
                    self.overrun_pending = true;
                } else {
                    self.rdr = self.rx_data;
                    self.rdrf = true;
                    self.framing_error = !rxd;
                    self.parity_error = self.rx_parity_error;
                }
                self.update_irq();
            }
            ShiftState::Idle | ShiftState::StartBit => {}
        }
    }

    /// One transmit clock. Returns the character whose stop bit has just gone out.
    pub fn clock_transmit(&mut self) -> Option<u8> {
        if self.in_reset() {
            return None;
        }
        self.tx_count += 1;
        if self.tx_count < self.divide() {
            return None;
        }
        self.tx_count = 0;
        let format = self.format();
        match self.tx_state {
            ShiftState::Idle | ShiftState::StartBit => {
                if self.control & 0x60 == 0x60 {
                    // Break.
                    self.txd = false;
                    return None;
                }
                self.txd = true;
                if self.tdr_empty {
                    return None;
                }
                self.tx_data = self.tdr;
                self.tdr_empty = true;
                self.tx_parity = (format.parity == Parity::Odd) as u8;
                self.tx_bit = 0;
                self.tx_state = ShiftState::DataBits;
                self.txd = false;
                self.update_irq();
            }
            ShiftState::DataBits => {
                let bit = self.tx_data >> self.tx_bit & 1;
                self.tx_parity ^= bit;
                self.txd = bit != 0;
                self.tx_bit += 1;
                if self.tx_bit == format.bits {
                    self.tx_state =
                        if format.parity == Parity::None { ShiftState::StopBits } else { ShiftState::ParityBit };
                    self.tx_bit = 0;
                }
            }
            ShiftState::ParityBit => {
                self.txd = self.tx_parity != 0;
                self.tx_state = ShiftState::StopBits;
            }
            ShiftState::StopBits => {
                self.txd = true;
                self.tx_bit += 1;
                if self.tx_bit == format.stop_bits {
                    self.tx_state = ShiftState::Idle;
                    return Some(if format.bits == 8 { self.tx_data } else { self.tx_data & 0x7F });
                }
            }
        }
        None
    }
}
