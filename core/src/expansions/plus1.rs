//! The Acorn Plus 1 (ALA11): two cartridge slots, an analogue port for joysticks and a Centronics printer port, with its
//! Expansion ROM in page 12. After MAME's electron/plus1.cpp (Nigel Barnes, BSD-3-Clause) and Elkulator's adc.c.
//!
//! - &FC70 W: start a conversion (ADC0844: bits 0-1 the channel, 2-3 the mode; 4 is single ended). R: the result, 8 bits.
//! - &FC71 W: a byte to the printer.
//! - &FC72 R: status, active low: b7 printer busy, b6 conversion done, b5 fire button 2, b4 fire button 1.
//!
//! The front slot (SK1) has pages 2 and 3, the rear (SK2) 0 and 1; both share page 13.

use serde::{Deserialize, Serialize};

use super::expansion::{Cartridge, CartridgeAccess, Select, and, filled};
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

const CONVERSION_MICROSECONDS: i64 = 40;

pub struct Plus1 {
    /// The slots: 0 is the front (SK1), 1 the rear (SK2).
    pub(crate) slots: [Option<Cartridge>; 2],
    pub(crate) has_disc_cartridge: bool,
    rom: Vec<u8>,

    /// The ADC's inputs, 0-255 (255 is left or up), for channels 1-4: the first joystick's x and y, then the second's.
    pub analogue: [u8; 4],
    /// Fire buttons, held down.
    pub fire: [bool; 2],

    pub(crate) adc_result: u8,
    /// Microseconds until the conversion finishes.
    adc_timer: i64,
    pub(crate) adc_done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plus1State {
    analogue: [u8; 4],
    fire0: bool,
    fire1: bool,
    adc_result: u8,
    adc_timer: i64,
    adc_done: bool,
    slots: Vec<DeviceState>,
}

impl Plus1 {
    pub fn new(rom: &[u8]) -> Self {
        // Expansion 1.00 is 4K, appearing twice in its 8K, and the 8K twice in the page.
        let mut image = if rom.is_empty() { vec![0xFF; 0x2000] } else { rom.to_vec() };
        while image.len() < 0x2000 {
            image.extend_from_within(..);
        }
        Plus1 {
            slots: [None, None],
            has_disc_cartridge: false,
            rom: filled(&image, 0x2000),
            analogue: [128; 4],
            fire: [false; 2],
            adc_result: 0,
            adc_timer: 0,
            adc_done: true,
        }
    }

    pub fn slots(&self) -> &[Option<Cartridge>; 2] {
        &self.slots
    }

    pub fn insert(&mut self, cartridge: Option<Cartridge>, slot: usize) {
        self.slots[slot] = cartridge;
        self.has_disc_cartridge = self.slots.iter().flatten().any(|c| matches!(c, Cartridge::Disc(_)));
    }

    /// Which slots a cartridge access goes to (0, 1 or both), and how it's addressed. (Both slots share page 13, and see
    /// all of FRED and JIM.)
    #[inline(always)]
    fn cartridge_access(address: u16, page: u8) -> Option<(std::ops::Range<usize>, CartridgeAccess)> {
        if address >= 0xC000 {
            let select = if address >> 8 == 0xFC { Select::Fred } else { Select::Jim };
            return Some((0..2, CartridgeAccess::new(select, (address & 0xFF) as usize)));
        }
        let offset = (address & 0x3FFF) as usize;
        let rom = CartridgeAccess::new(Select::ROM { qa: page & 1 != 0 }, offset);
        match page {
            0 | 1 => Some((1..2, rom)),
            2 | 3 => Some((0..1, rom)),
            13 => Some((0..2, CartridgeAccess::new(Select::Page13, offset))),
            _ => None,
        }
    }

    pub fn read(&mut self, address: u16, page: u8) -> Option<u8> {
        let mut data = None;
        if let Some((slots, access)) = Self::cartridge_access(address, page) {
            for cartridge in self.slots[slots].iter_mut().flatten() {
                data = and(data, cartridge.read(access));
            }
        }
        and(data, self.own_read(address, page))
    }

    pub fn peek(&self, address: u16, page: u8) -> Option<u8> {
        let mut data = None;
        if let Some((slots, access)) = Self::cartridge_access(address, page) {
            for cartridge in self.slots[slots].iter().flatten() {
                data = and(data, cartridge.peek(access));
            }
        }
        and(data, self.own_read(address, page))
    }

    /// The Plus 1's own ROM and registers.
    fn own_read(&self, address: u16, page: u8) -> Option<u8> {
        match address {
            0x8000..0xC000 if page == 12 => Some(self.rom[(address & 0x1FFF) as usize]),
            0xFC70 => Some(self.adc_result),
            0xFC72 => {
                let mut status = 0x0F;
                if !self.adc_done {
                    status |= 0x40;
                }
                if !self.fire[0] {
                    status |= 0x10;
                }
                if !self.fire[1] {
                    status |= 0x20;
                }
                Some(status)
            }
            _ => None,
        }
    }

    pub fn write(&mut self, address: u16, value: u8, page: u8) {
        if let Some((slots, access)) = Self::cartridge_access(address, page) {
            for cartridge in self.slots[slots].iter_mut().flatten() {
                cartridge.write(access, value);
            }
        }
        if address == 0xFC70 {
            self.start_conversion(value);
        }
    }

    /// The ADC0844: channel in bits 0-1; bits 2-3 0 or 2 are differential against the paired channel, 1 single ended, 3
    /// against channel 4.
    fn start_conversion(&mut self, value: u8) {
        let channel = (value & 3) as usize;
        let input = |channel: usize| self.analogue[channel] as i32;
        let result = match value >> 2 & 3 {
            1 => input(channel),
            3 => input(channel) - input(3) + 128,
            _ => input(channel) - input(channel ^ 1) + 128,
        };
        self.adc_result = result.clamp(0, 255) as u8;
        self.adc_done = false;
        self.adc_timer = CONVERSION_MICROSECONDS;
    }

    #[inline(always)]
    pub fn tick(&mut self) {
        if self.adc_timer > 0 {
            self.adc_timer -= 1;
            if self.adc_timer == 0 {
                self.adc_done = true;
            }
        }
        for cartridge in self.slots.iter_mut().flatten() {
            cartridge.tick();
        }
    }

    #[inline(always)]
    pub fn irq(&self) -> bool {
        self.slots.iter().flatten().any(Cartridge::irq)
    }

    #[inline(always)]
    pub fn nmi(&self) -> bool {
        self.slots.iter().flatten().any(Cartridge::nmi)
    }

    pub fn reset(&mut self, power_on: bool) {
        for cartridge in self.slots.iter_mut().flatten() {
            cartridge.reset(power_on);
        }
    }

    #[inline(always)]
    pub fn sound_level(&self) -> f32 {
        self.slots.iter().flatten().fold(0.0, |level, cartridge| level + cartridge.sound_level())
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::Plus1(Payload {
            value: Plus1State {
                analogue: self.analogue,
                fire0: self.fire[0],
                fire1: self.fire[1],
                adc_result: self.adc_result,
                adc_timer: self.adc_timer,
                adc_done: self.adc_done,
                slots: self
                    .slots
                    .iter()
                    .map(|slot| slot.as_ref().map_or(DeviceState::None {}, Cartridge::saved_state))
                    .collect(),
            },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::Plus1(Payload { value: s }) = state else { return };
        self.analogue = s.analogue;
        self.fire = [s.fire0, s.fire1];
        self.adc_result = s.adc_result;
        self.adc_timer = s.adc_timer;
        self.adc_done = s.adc_done;
        for (slot, saved) in self.slots.iter_mut().zip(&s.slots) {
            if let Some(cartridge) = slot {
                cartridge.restore(saved);
            }
        }
    }

    /// Sets a joystick's position (x and y from -1, left or down, to 1, right or up, as a game controller gives them) and
    /// fire button. The ADC reads high for left and up.
    pub fn set_joystick(&mut self, index: usize, x: f64, y: f64, fire: bool) {
        if index > 1 {
            return;
        }
        let channel = |value: f64| ((1.0 + value.clamp(-1.0, 1.0)) * 127.5).round() as u8;
        self.analogue[index * 2] = channel(-x);
        self.analogue[index * 2 + 1] = channel(y);
        self.fire[index] = fire;
    }
}
