//! The ElkSD-Plus 1 (RAMTOP Retro): an SD card on an SPI port, for MMFS, with 32K of RAM. After MAME's
//! electron/cart/elksdp1.cpp (Nigel Barnes, BSD-3-Clause). The ROM (MMFS, built for it) and the card are the user's.
//!
//! - &FC80 R: the byte received. W: a byte to send (8 clocks).
//! - &FC81 R: b0 set while sending. W: b0 set, the fast clock (8MHz; else 500kHz).
//!
//! RAM fills the odd page and &B600-&BFFF of the even (the ROM's below).

use serde::{Deserialize, Serialize};

use super::expansion::{CartridgeAccess, Select, filled};
use crate::devices::sd_card::{SDCard, SDCardState, SDCardStorage};
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

pub struct ElkSDCartridge {
    rom: Vec<u8>,
    ram: Vec<u8>,
    pub card: SDCard,
    in_latch: u8,
    pending: Option<u8>,
    /// 1MHz ticks till the byte's sent.
    busy: i64,
    fast_clock: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElkSDState {
    ram: Vec<u8>,
    in_latch: u8,
    pending: Option<u8>,
    busy: i64,
    fast_clock: bool,
    card: SDCardState,
}

impl ElkSDCartridge {
    pub fn new(rom: &[u8], storage: Option<Box<dyn SDCardStorage>>) -> Self {
        ElkSDCartridge {
            rom: filled(rom, 0x4000),
            ram: vec![0; 0x8000],
            card: SDCard::new(storage),
            in_latch: 0xFF,
            pending: None,
            busy: 0,
            fast_clock: false,
        }
    }

    #[inline(always)]
    fn ram_index(qa: bool, offset: usize) -> Option<usize> {
        let offset = offset & 0x3FFF;
        (qa || offset >= 0x3600).then_some(offset | if qa { 0x4000 } else { 0 })
    }

    pub fn read(&self, access: CartridgeAccess) -> Option<u8> {
        match (access.select, access.offset) {
            (Select::Fred, 0x80) => Some(self.in_latch),
            (Select::Fred, 0x81) => Some((self.busy > 0) as u8),
            (Select::ROM { qa }, offset) => Some(match Self::ram_index(qa, offset) {
                Some(i) => self.ram[i],
                None => self.rom[offset & 0x3FFF],
            }),
            _ => None,
        }
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match (access.select, access.offset) {
            (Select::Fred, 0x80) => {
                self.pending = Some(value);
                // 16 half-clocks: 2us at 8MHz, 32us at 500kHz.
                self.busy = if self.fast_clock { 2 } else { 32 };
            }
            (Select::Fred, 0x81) => self.fast_clock = value & 1 != 0,
            (Select::ROM { qa }, offset) => {
                if let Some(i) = Self::ram_index(qa, offset) {
                    self.ram[i] = value;
                }
            }
            _ => {}
        }
    }

    #[inline]
    pub fn tick(&mut self) {
        if self.busy <= 0 {
            return;
        }
        self.busy -= 1;
        if self.busy == 0
            && let Some(byte) = self.pending.take()
        {
            self.in_latch = self.card.exchange(byte);
        }
    }

    pub fn reset(&mut self, power_on: bool) {
        self.busy = 0;
        self.pending = None;
        if power_on {
            self.ram.fill(0);
            self.card.restore(&SDCardState { idle: true });
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::ElkSD(Payload {
            value: ElkSDState {
                ram: self.ram.clone(),
                in_latch: self.in_latch,
                pending: self.pending,
                busy: self.busy,
                fast_clock: self.fast_clock,
                card: self.card.state(),
            },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::ElkSD(Payload { value: s }) = state else { return };
        if s.ram.len() == self.ram.len() {
            self.ram.clone_from(&s.ram);
        }
        self.in_latch = s.in_latch;
        self.pending = s.pending;
        self.busy = s.busy;
        self.fast_clock = s.fast_clock;
        self.card.restore(&s.card);
    }
}
