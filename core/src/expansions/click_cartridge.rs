//! Slogger's Click: a real-time clock, 32K of battery-backed RAM, and a button (the "click") that interrupts whatever's
//! running, for its ROM's utilities. After MAME's electron/cart/click.cpp (Nigel Barnes, BSD-3-Clause). The ROM is the
//! user's.
//!
//! - &FCF8 W: the clock's address. &FCF9 R/W: the clock's data.
//! - &FCFC R/W: the page register: b0-1 the ROM's 8K page, shown at &8000-&9FFF; b2-3 the RAM's, at &A000-&BFFF.
//!
//! It answers in both of the slot's pages. The button holds IRQ while pressed.

use serde::{Deserialize, Serialize};

use super::expansion::{CartridgeAccess, Select, filled};
use super::ram_cartridges::SAVE_TICKS;
use crate::devices::{DateParts, MC146818};
use crate::state::Data;
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

pub struct ClickCartridge {
    rom: Vec<u8>,
    pub(crate) ram: Vec<u8>,
    rtc: MC146818,
    page: u8,
    /// The button, held down.
    pub button_down: bool,

    /// The RAM's contents, once they've changed, to be kept.
    pub(crate) changed: Option<Vec<u8>>,
    dirty: bool,
    ticks_since_save: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClickState {
    ram: Data,
    rtc: MC146818,
    page: u8,
}

impl ClickCartridge {
    /// `rom`: up to 32K (four 8K pages); `ram`, what the RAM held; `now`, for the clock.
    pub fn new(rom: &[u8], ram: Option<&[u8]>, now: &DateParts) -> Self {
        let mut rtc = MC146818::new(&[0; MC146818::RAM_SIZE]);
        rtc.set_time(now);
        ClickCartridge {
            rom: filled(rom, 0x8000),
            ram: ram.filter(|ram| ram.len() == 0x8000).map_or_else(|| vec![0; 0x8000], <[u8]>::to_vec),
            rtc,
            page: 0,
            button_down: false,
            changed: None,
            dirty: false,
            ticks_since_save: 0,
        }
    }

    pub fn read(&mut self, access: CartridgeAccess) -> Option<u8> {
        if access.select == Select::Fred && access.offset == 0xF9 {
            return Some(self.rtc.read());
        }
        self.peek(access)
    }

    pub fn peek(&self, access: CartridgeAccess) -> Option<u8> {
        match access.select {
            Select::Fred => (access.offset == 0xFC).then_some(self.page),
            Select::ROM { .. } => {
                let offset = access.offset & 0x1FFF;
                Some(if access.offset & 0x3FFF < 0x2000 {
                    self.rom[((self.page & 0x03) as usize) << 13 | offset]
                } else {
                    self.ram[((self.page >> 2 & 0x03) as usize) << 13 | offset]
                })
            }
            _ => None,
        }
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match (access.select, access.offset) {
            (Select::Fred, 0xF8) => self.rtc.set_address(value),
            (Select::Fred, 0xF9) => self.rtc.set_data(value),
            (Select::Fred, 0xFC) => self.page = value,
            (Select::ROM { .. }, offset) if offset & 0x3FFF >= 0x2000 => {
                let index = ((self.page >> 2 & 0x03) as usize) << 13 | (offset & 0x1FFF);
                if self.ram[index] != value {
                    self.ram[index] = value;
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    #[inline]
    pub fn tick(&mut self) {
        self.rtc.update();
        // Saved at most every 50ms, once writes stop for that long.
        if !self.dirty {
            return;
        }
        self.ticks_since_save += 1;
        if self.ticks_since_save >= SAVE_TICKS {
            self.ticks_since_save = 0;
            self.dirty = false;
            self.changed = Some(self.ram.clone());
        }
    }

    pub fn irq(&self) -> bool {
        self.button_down
    }

    pub fn reset(&mut self) {
        self.page = 0;
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::Click(Payload {
            value: ClickState { ram: self.ram.clone().into(), rtc: self.rtc.clone(), page: self.page },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::Click(Payload { value: s }) = state else { return };
        if s.ram.len() == self.ram.len() {
            self.ram.clone_from(&s.ram);
        }
        self.rtc = s.rtc.clone();
        self.page = s.page;
    }
}
