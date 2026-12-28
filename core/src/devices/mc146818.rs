//! MC146818 real-time clock and CMOS RAM (the Master 128's, and in Slogger's Click cartridge).
//!
//! A port of b2's MC146818.cpp (Copyright (C) Tom Seddon, GPLv3). Updated at 1MHz; the time ticks once a second. Alarms
//! and periodic interrupts aren't emulated (the MOS doesn't use them).

use serde::{Deserialize, Serialize};

use crate::state::arrays;

mod register {
    pub const SECONDS: usize = 0;
    pub const MINUTES: usize = 2;
    pub const HOURS: usize = 4;
    pub const DAY_OF_WEEK: usize = 6;
    pub const DAY_OF_MONTH: usize = 7;
    pub const MONTH: usize = 8;
    pub const YEAR: usize = 9;
    pub const A: usize = 10;
    pub const B: usize = 11;
    pub const C: usize = 12;
    pub const D: usize = 13;
    pub const FIRST_RAM_BYTE: usize = 14;
}

fn read_only_mask(register: usize) -> u8 {
    match register {
        register::A => 0x80,
        register::C | register::D => 0xFF,
        _ => 0,
    }
}

/// A local date and time. (The core has no clock of its own: the host says what the time is.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DateParts {
    pub year: i64,
    /// 1-12.
    pub month: i64,
    /// 1-31.
    pub day: i64,
    /// 1-7, from Sunday.
    pub weekday: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
}

impl Default for DateParts {
    /// 5/12/78 is Acorn's birthday.
    fn default() -> Self {
        DateParts { year: 1978, month: 12, day: 5, weekday: 3, hour: 12, minute: 0, second: 0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MC146818 {
    #[serde(with = "arrays")]
    registers: [u8; 64],
    /// The selected register.
    address: u8,
    counter: i64,
}

impl Default for MC146818 {
    fn default() -> Self {
        Self::new(&Self::DEFAULT_MASTER_128_RAM)
    }
}

impl MC146818 {
    pub const RAM_SIZE: usize = 50;

    /// Default Master 128 CMOS settings, as jsbeeb: MODE 7, DFS and BASIC, CAPS (location 11 bit 5; jsbeeb has SHCAPS),
    /// 6ms drive step rate (*CONFIGURE FDRIVE 0). The rest is 0.
    pub const DEFAULT_MASTER_128_RAM: [u8; 17] =
        [0x00, 0xFE, 0x00, 0xEB, 0x00, 0xC9, 0xFF, 0xFF, 0x12, 0x00, 0x17, 0xE0, 0x1E, 0x05, 0x00, 0x35, 0xA6];

    pub fn new(ram: &[u8]) -> Self {
        let mut clock = MC146818 { registers: [0; 64], address: 0, counter: 0 };
        // 24 hour clock, BCD: the format the MOS uses.
        clock.registers[register::B] = 0x02;
        clock.set_ram(ram);
        clock.set_time(&DateParts::default());
        clock
    }

    // Bus interface

    pub fn address(&self) -> u8 {
        self.address
    }

    pub fn set_address(&mut self, value: u8) {
        self.address = value & 63;
    }

    fn index(&self) -> usize {
        (self.address & 63) as usize
    }

    pub fn read(&mut self) -> u8 {
        if self.index() == register::D {
            // Valid RAM and time.
            self.registers[register::D] |= 0x80;
        }
        self.registers[self.index()]
    }

    pub fn set_data(&mut self, value: u8) {
        let index = self.index();
        let mask = read_only_mask(index);
        self.registers[index] = self.registers[index] & mask | value & !mask;
    }

    /// Advances 1us.
    #[inline]
    pub fn update(&mut self) {
        if self.counter > 0 {
            self.counter -= 1;
            return;
        }
        self.counter = 1_000_000;
        self.tick();
    }

    // CMOS RAM

    pub fn ram(&self) -> &[u8] {
        &self.registers[register::FIRST_RAM_BYTE..]
    }

    /// (Any there aren't are 0.)
    pub fn set_ram(&mut self, data: &[u8]) {
        for (i, byte) in self.registers[register::FIRST_RAM_BYTE..].iter_mut().enumerate() {
            *byte = data.get(i).copied().unwrap_or(0);
        }
    }

    // Time

    fn binary(&self) -> bool {
        self.registers[register::B] & 0x04 != 0
    }
    fn twenty_four_hour(&self) -> bool {
        self.registers[register::B] & 0x02 != 0
    }
    fn setting_time(&self) -> bool {
        self.registers[register::B] & 0x80 != 0
    }

    pub fn set_time(&mut self, t: &DateParts) {
        self.set_clamped(register::YEAR, t.year % 100, 0, 99);
        self.set_clamped(register::MONTH, t.month, 1, 12);
        self.set_clamped(register::DAY_OF_MONTH, t.day, 1, 31);
        self.set_clamped(register::DAY_OF_WEEK, t.weekday, 1, 7);
        self.set_hours(t.hour);
        self.set_clamped(register::MINUTES, t.minute, 0, 59);
        self.set_clamped(register::SECONDS, t.second, 0, 59);
    }

    fn value(&self, register: usize) -> i64 {
        let v = self.registers[register] as i64;
        if self.binary() { v } else { (v >> 4).min(9) * 10 + (v & 0x0F).min(9) }
    }

    fn set(&mut self, register: usize, value: i64) {
        self.registers[register] = if self.binary() { value } else { value % 10 + value / 10 % 10 * 16 } as u8;
    }

    fn set_clamped(&mut self, register: usize, value: i64, low: i64, high: i64) {
        self.set(register, value.clamp(low, high));
    }

    /// Returns true if the value wrapped.
    fn increment(&mut self, register: usize, high: i64, reset: i64) -> bool {
        let n = self.value(register) + 1;
        let wrapped = n > high;
        self.set(register, if wrapped { reset } else { n });
        wrapped
    }

    fn hours(&self) -> i64 {
        if self.twenty_four_hour() {
            return self.value(register::HOURS);
        }
        let raw = self.registers[register::HOURS] as i64;
        let h = if self.binary() { raw & 0x7F } else { (raw >> 4 & 7) * 10 + (raw & 0x0F).min(9) } - 1;
        if raw & 0x80 != 0 { h + 12 } else { h }
    }

    fn set_hours(&mut self, hours: i64) {
        let h = hours.clamp(0, 23);
        if self.twenty_four_hour() {
            self.set(register::HOURS, h);
        } else {
            self.set(register::HOURS, 1 + h % 12);
            if h >= 12 {
                self.registers[register::HOURS] |= 0x80;
            }
        }
    }

    fn tick(&mut self) {
        if self.setting_time() || !self.increment(register::SECONDS, 59, 0) || !self.increment(register::MINUTES, 59, 0)
        {
            return;
        }
        let h = self.hours() + 1;
        let wrapped_day = h > 23;
        self.set_hours(if wrapped_day { 0 } else { h });
        if !wrapped_day {
            return;
        }
        self.increment(register::DAY_OF_WEEK, 7, 1);
        let year = self.value(register::YEAR);
        let month = (self.value(register::MONTH) - 1).clamp(0, 11) as usize;
        let days =
            if month == 1 && year & 3 == 0 { 29 } else { [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month] };
        if self.increment(register::DAY_OF_MONTH, days, 1) && self.increment(register::MONTH, 12, 1) {
            self.increment(register::YEAR, 99, 0);
        }
    }
}
