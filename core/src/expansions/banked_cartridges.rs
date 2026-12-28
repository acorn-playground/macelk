//! Cartridges that page a big ROM (or flash) through the slot's pages. After MAME's electron/cart/mgc.cpp and sp64.cpp
//! (Nigel Barnes, BSD-3-Clause).

use serde::{Deserialize, Serialize};

use super::expansion::{CartridgeAccess, Select, filled};
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

/// The Mega Games Cartridge: 4MB of flash holding dozens of games, paged 16K at a time (needs a Plus 1 or a Rombox Plus).
/// The user supplies the image.
///
/// - &FC00 W: the page (b0-b6).
/// - &FC08 W: control: b2 set, b1 chooses the half for both of the slot's pages; b2 clear, the even page shows the upper
///   half and the odd page the lower.
///
/// Writes to the pages write the flash (the menu keeps its settings there).
pub struct MegaGamesCartridge {
    flash: Vec<u8>,
    page_latch: u8,
    control_latch: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MegaGamesState {
    page_latch: u8,
    control_latch: u8,
}

impl MegaGamesCartridge {
    pub const SIZE: usize = 0x40_0000;

    pub fn new(image: &[u8]) -> Self {
        MegaGamesCartridge { flash: filled(image, Self::SIZE), page_latch: 0, control_latch: 0 }
    }

    #[inline(always)]
    fn index(&self, qa: bool, offset: usize) -> usize {
        let mode = if self.control_latch & 0x04 != 0 { (self.control_latch >> 1 & 1) as usize } else { !qa as usize };
        (offset & 0x3FFF) | (self.page_latch as usize) << 14 | mode << 21
    }

    pub fn read(&self, access: CartridgeAccess) -> Option<u8> {
        let Select::ROM { qa } = access.select else { return None };
        Some(self.flash[self.index(qa, access.offset)])
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match (access.select, access.offset) {
            (Select::Fred, 0x00) => self.page_latch = value & 0x7F,
            (Select::Fred, 0x08) => self.control_latch = value & 0x07,
            (Select::ROM { qa }, offset) => {
                let index = self.index(qa, offset);
                self.flash[index] = value;
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.page_latch = 0;
        self.control_latch = 0;
    }

    /// (The flash isn't saved, as it's 4MB: only the latches.)
    pub fn saved_state(&self) -> DeviceState {
        DeviceState::MegaGames(Payload {
            value: MegaGamesState { page_latch: self.page_latch, control_latch: self.control_latch },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::MegaGames(Payload { value: s }) = state else { return };
        self.page_latch = s.page_latch & 0x7F;
        self.control_latch = s.control_latch & 0x07;
    }
}

/// Slogger's Stop Press 64: the desktop publisher, its ROMs paged 16K at a time through the even page, with 8K of RAM in
/// the odd page.
///
/// - &FCFA R/W: the page register.
pub struct StopPress64Cartridge {
    rom: Vec<u8>,
    ram: Vec<u8>,
    page: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StopPress64State {
    ram: Vec<u8>,
    page: u8,
}

impl StopPress64Cartridge {
    pub fn new(rom: &[u8]) -> Self {
        // Whole 16K pages, as many as the image fills.
        let pages = rom.len().div_ceil(0x4000).max(1);
        StopPress64Cartridge { rom: filled(rom, pages * 0x4000), ram: vec![0; 0x2000], page: 0 }
    }

    pub fn read(&self, access: CartridgeAccess) -> Option<u8> {
        match access.select {
            Select::Fred => (access.offset == 0xFA).then_some(self.page),
            Select::ROM { qa: false } => {
                Some(self.rom[((self.page as usize) << 14 | (access.offset & 0x3FFF)) % self.rom.len()])
            }
            Select::ROM { qa: true } => Some(self.ram[access.offset & 0x1FFF]),
            _ => None,
        }
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match access.select {
            Select::Fred if access.offset == 0xFA => self.page = value,
            Select::ROM { qa: true } => self.ram[access.offset & 0x1FFF] = value,
            _ => {}
        }
    }

    pub fn reset(&mut self, power_on: bool) {
        self.page = 0;
        if power_on {
            self.ram.fill(0);
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::StopPress64(Payload { value: StopPress64State { ram: self.ram.clone(), page: self.page } })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::StopPress64(Payload { value: s }) = state else { return };
        if s.ram.len() == self.ram.len() {
            self.ram.clone_from(&s.ram);
        }
        self.page = s.page;
    }
}
