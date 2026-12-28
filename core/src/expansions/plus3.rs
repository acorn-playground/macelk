//! The Acorn Plus 3 (ALA13): a WD1770 disc controller and a 3.5" drive (and a socket for a second), with Acorn's ADFS in
//! page 4. After MAME's electron/plus3.cpp (Nigel Barnes, BSD-3-Clause).
//!
//! - &FCC0 W: drive control: b0 drive 0, b1 drive 1, b2 the upper side, b3 single density, b5 clear holds the 1770 in reset
//!   (the same as Acorn's 1770 board for the BBC Micro).
//! - &FCC4-&FCC7: the 1770's registers.
//!
//! The 1770's interrupt is the NMI. A DFS can be fitted alongside ADFS (in another page): ACP's 1770 DFS, as Elkulator
//! offers, which keeps its workspace in its own page, so that page is writable.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::expansion::filled;
use crate::discs::wd1770::{ControlLayout, FDCVariant, WD1770, WD1770State};
use crate::state::Data;
use crate::state::device_state::DeviceState;
use crate::state::swift::{Payload, pages};

/// A ROM the Plus 3 provides: its page, image, and whether it can be written (RAM).
pub struct PagedROM {
    pub page: u8,
    pub image: Vec<u8>,
    pub writable: bool,
}

impl PagedROM {
    pub fn new(page: u8, image: &[u8], writable: bool) -> Self {
        PagedROM { page, image: filled(image, 0x4000), writable }
    }
}

pub struct Plus3 {
    pub fdc: WD1770,
    pub(crate) roms: Vec<PagedROM>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plus3State {
    fdc: WD1770State,
    /// The writable pages' contents (the DFS's workspace).
    #[serde(with = "pages")]
    ram: BTreeMap<u8, Data>,
}

impl Plus3 {
    pub fn new(roms: Vec<PagedROM>) -> Self {
        Plus3 { fdc: WD1770::new(FDCVariant::WD1770), roms }
    }

    /// What isn't the 1770's.
    fn own_read(&self, address: u16, page: u8) -> Option<u8> {
        if address < 0xC000 {
            return self.roms.iter().find(|rom| rom.page == page).map(|rom| rom.image[(address & 0x3FFF) as usize]);
        }
        // The drive latch is write only, but reads &FF (as in MAME): ADFS looks for the Plus 3 by checking bits 0-1 aren't
        // 0.
        (address == 0xFCC0).then_some(0xFF)
    }

    pub fn read(&mut self, address: u16, page: u8) -> Option<u8> {
        match address {
            0xFCC4..=0xFCC7 => Some(self.fdc.read(address & 3)),
            _ => self.own_read(address, page),
        }
    }

    pub fn peek(&self, address: u16, page: u8) -> Option<u8> {
        match address {
            0xFCC4..=0xFCC7 => Some(self.fdc.peek(address & 3)),
            _ => self.own_read(address, page),
        }
    }

    pub fn write(&mut self, address: u16, value: u8, page: u8) {
        match address {
            ..0xC000 => {
                if let Some(rom) = self.roms.iter_mut().find(|rom| rom.page == page)
                    && rom.writable
                {
                    rom.image[(address & 0x3FFF) as usize] = value;
                }
            }
            0xFCC0 => self.fdc.write_control(value, ControlLayout::Acorn1770),
            0xFCC4..=0xFCC7 => self.fdc.write(address & 3, value),
            _ => {}
        }
    }

    pub fn reset(&mut self, power_on: bool) {
        if power_on {
            self.fdc.power_on_reset();
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        let ram = self.roms.iter().filter(|rom| rom.writable).map(|rom| (rom.page, rom.image.clone().into())).collect();
        DeviceState::Plus3(Payload { value: Plus3State { fdc: self.fdc.state(), ram } })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::Plus3(Payload { value: s }) = state else { return };
        self.fdc.restore(&s.fdc);
        for rom in self.roms.iter_mut().filter(|rom| rom.writable) {
            if let Some(data) = s.ram.get(&rom.page)
                && data.len() == 0x4000
            {
                rom.image.clone_from(data);
            }
        }
    }
}
