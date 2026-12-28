//! Sideways RAM cartridges for the Plus 1's slots, as MAME's electron/cart abr.cpp and aqr.cpp (Nigel Barnes,
//! BSD-3-Clause). With their utilities (or anything that writes to &8000-&BFFF with the page selected) they take ROM
//! images, which the OS finds after BREAK.

use serde::{Deserialize, Serialize};

use super::expansion::{CartridgeAccess, Select};
use crate::state::Data;
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

/// Battery-backed RAM is saved at most every 50ms (in microseconds), once writes stop for that long.
pub(crate) const SAVE_TICKS: u32 = 50_000;

/// Where in 32K a ROM access goes: the slot's two pages, one after the other.
#[inline(always)]
fn both_pages(qa: bool, offset: usize) -> usize {
    offset & 0x3FFF | if qa { 0x4000 } else { 0 }
}

/// Advanced Computer Products' Advanced Battery-backed RAM: 32K, the slot's two pages, each write-protected by writing to
/// &FCDD (lower) or &FCDF (upper), and unprotected by &FCDC or &FCDE. Its battery keeps what's in it: `changed` has the
/// contents after a write, at most every frame or so, to keep them.
pub struct BatteryBackedRAMCartridge {
    ram: Vec<u8>,
    locked: [bool; 2],
    pub(crate) changed: Option<Vec<u8>>,
    dirty: bool,
    ticks_since_save: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatteryBackedRAMState {
    ram: Data,
    locked0: bool,
    locked1: bool,
}

impl BatteryBackedRAMCartridge {
    pub fn new(contents: Option<&[u8]>) -> Self {
        BatteryBackedRAMCartridge {
            ram: contents.filter(|c| c.len() == 0x8000).map_or_else(|| vec![0xFF; 0x8000], <[u8]>::to_vec),
            locked: [false; 2],
            changed: None,
            dirty: false,
            ticks_since_save: 0,
        }
    }

    pub fn read(&self, access: CartridgeAccess) -> Option<u8> {
        let Select::ROM { qa } = access.select else { return None };
        Some(self.ram[both_pages(qa, access.offset)])
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match access.select {
            Select::Fred => match access.offset & 0xFF {
                0xDC => self.locked[0] = false,
                0xDD => self.locked[0] = true,
                0xDE => self.locked[1] = false,
                0xDF => self.locked[1] = true,
                _ => {}
            },
            Select::ROM { qa } if !self.locked[qa as usize] => {
                let byte = &mut self.ram[both_pages(qa, access.offset)];
                if *byte != value {
                    *byte = value;
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    #[inline]
    pub fn tick(&mut self) {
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

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::BatteryBackedRAM(Payload {
            value: BatteryBackedRAMState {
                ram: self.ram.clone().into(),
                locked0: self.locked[0],
                locked1: self.locked[1],
            },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::BatteryBackedRAM(Payload { value: s }) = state else { return };
        if s.ram.len() == 0x8000 {
            self.ram.clone_from(&s.ram);
            self.locked = [s.locked0, s.locked1];
        }
    }
}

/// Advanced Computer Products' Advanced Quarter Meg RAM: 256K in sixteen 16K banks, the one chosen by writing to &FCFC seen
/// in both the slot's pages. (&FCFD and &FCFE set and clear a lock MAME doesn't act on; nor does this.)
pub struct QuarterMegRAMCartridge {
    ram: Vec<u8>,
    bank: u8,
    lock: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuarterMegRAMState {
    ram: Data,
    bank: u8,
    lock: bool,
}

impl Default for QuarterMegRAMCartridge {
    fn default() -> Self {
        QuarterMegRAMCartridge { ram: vec![0; 0x40000], bank: 0, lock: false }
    }
}

impl QuarterMegRAMCartridge {
    #[inline(always)]
    fn index(&self, offset: usize) -> usize {
        offset & 0x3FFF | ((self.bank & 0x0F) as usize) << 14
    }

    pub fn read(&self, access: CartridgeAccess) -> Option<u8> {
        matches!(access.select, Select::ROM { .. }).then(|| self.ram[self.index(access.offset)])
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match access.select {
            Select::Fred => match access.offset & 0xFF {
                0xFC => self.bank = value,
                0xFD => self.lock = false,
                0xFE => self.lock = true,
                _ => {}
            },
            Select::ROM { .. } => {
                let index = self.index(access.offset);
                self.ram[index] = value;
            }
            _ => {}
        }
    }

    pub fn reset(&mut self, power_on: bool) {
        if power_on {
            self.bank = 0;
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::QuarterMegRAM(Payload {
            value: QuarterMegRAMState { ram: self.ram.clone().into(), bank: self.bank, lock: self.lock },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::QuarterMegRAM(Payload { value: s }) = state else { return };
        if s.ram.len() == 0x40000 {
            self.ram.clone_from(&s.ram);
            self.bank = s.bank;
            self.lock = s.lock;
        }
    }
}
