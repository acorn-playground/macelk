//! uPD7002 analogue to digital converter (joysticks).
//!
//! A port of b2's adc.cpp (Copyright (C) Tom Seddon, GPLv3).

use serde::{Deserialize, Serialize};

const CONVERSION_TIME_10_BIT: u16 = 10_000;
const CONVERSION_TIME_8_BIT: u16 = 4_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UPD7002 {
    /// Channel inputs, 0-1023. (1023 is what b2 uses with nothing connected.)
    pub channels: [u16; 4],

    /// Status: channel (bits 0-1), flag (2), 10-bit (3), MSBs (4-5), not busy (6), not end of conversion (7).
    status: u8,
    analogue: u16,
    /// Result of the previous conversion, left-justified.
    digital: u16,
    /// Microseconds left in the current conversion.
    timer: u16,
}

impl Default for UPD7002 {
    fn default() -> Self {
        UPD7002 { channels: [1023; 4], status: 0xC0, analogue: 0, digital: 0, timer: 0 }
    }
}

impl UPD7002 {
    pub fn read(&mut self, register: u16) -> u8 {
        if register & 3 == 1 {
            self.status |= 0x80;
        }
        self.peek(register)
    }

    pub fn peek(&self, register: u16) -> u8 {
        match register & 3 {
            0 => self.status,
            1 => (self.digital >> 8) as u8,
            _ => self.digital as u8,
        }
    }

    pub fn write(&mut self, register: u16, value: u8) {
        // Only register 0 (start conversion) does anything.
        if register & 3 != 0 {
            return;
        }
        self.timer = if value & 0x08 != 0 { CONVERSION_TIME_10_BIT } else { CONVERSION_TIME_8_BIT };
        // Busy; end of conversion not yet.
        self.status = value & 0x0F | ((self.digital >> 14) as u8) << 4 | 0x80;
        self.analogue = self.channels[(value & 3) as usize];
    }

    /// Advances 1us. Returns the inverted end-of-conversion signal.
    #[inline]
    pub fn update(&mut self) -> bool {
        if self.timer > 0 {
            self.timer -= 1;
            if self.timer == 0 {
                self.digital = self.analogue << 6;
                self.status = (self.status & 0x0F) | ((self.digital >> 14) as u8) << 4 | 0x40;
            }
        }
        self.status & 0x80 != 0
    }
}
