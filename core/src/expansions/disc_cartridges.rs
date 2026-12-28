//! Disc interfaces in a cartridge: a WD1770 and two 5¼-inch drives, with the interface's own DFS in the slot's two pages.
//! After MAME's electron/cart/ap34.cpp, peg400.cpp and stlefs.cpp (Nigel Barnes, BSD-3-Clause). The ROMs are the user's:
//! MacElk includes none.
//!
//! All three put the 1770's drive latch at &FCC0 and its registers at &FCC4-&FCC7, as the Plus 3 does:
//!
//! - &FCC0 W: b0 drive 0, b1 drive 1, b2 the upper side, b3 single density; b4 and b5 differ (below).
//!
//! The differences:
//!
//! - P.R.E.S. Advanced Plus 3/4 (AP34): b5 clear holds the 1770 in reset. Neither the 1770's DRQ nor its INTRQ is
//!   connected: its DFS polls. 4K of RAM at &B000-&BFFF in the even page.
//! - Slogger Pegasus 400: b4 sends DRQ to NMI; b5 loads the head (the 1770 isn't reset by it). 2K of RAM at &B800-&BFFF in
//!   the even page.
//! - Solidisk EFS: b5 clear holds the 1770 in reset; DRQ is the NMI and INTRQ the IRQ.

use serde::{Deserialize, Serialize};

use super::expansion::{CartridgeAccess, Select, filled};
use crate::discs::wd1770::{ControlLayout, FDCVariant, WD1770, WD1770State};
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Model {
    #[serde(rename = "ap34")]
    AP34,
    Pegasus400,
    SolidiskEFS,
}

impl Model {
    pub const ALL: [Self; 3] = [Self::AP34, Self::Pegasus400, Self::SolidiskEFS];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::AP34 => "P.R.E.S. Advanced Plus 3/4",
            Self::Pegasus400 => "Slogger Pegasus 400",
            Self::SolidiskEFS => "Solidisk EFS",
        }
    }

    /// The RAM in the even page: the offsets in the page it's at.
    fn ram(self) -> std::ops::Range<usize> {
        match self {
            Self::AP34 => 0x3000..0x4000,
            Self::Pegasus400 => 0x3800..0x4000,
            Self::SolidiskEFS => 0..0,
        }
    }
}

pub struct DiscCartridge {
    pub model: Model,
    pub fdc: WD1770,
    /// The two pages' ROMs: the even page's, then the odd's.
    rom: Vec<u8>,
    ram: Vec<u8>,
    /// Pegasus 400: DRQ is sent to NMI.
    drq_nmi: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscCartridgeState {
    fdc: WD1770State,
    ram: Vec<u8>,
    #[serde(rename = "drqNMI")]
    drq_nmi: bool,
}

impl DiscCartridge {
    /// `rom`: 16K (the even page; the odd's mirrors it), 8K (mirrored throughout), or 32K (both pages).
    pub fn new(model: Model, rom: &[u8]) -> Self {
        let mut image = rom.to_vec();
        for size in [0x2000, 0x4000] {
            if image.len() <= size {
                image = filled(&image, size).repeat(2);
            }
        }
        DiscCartridge {
            model,
            fdc: WD1770::new(FDCVariant::WD1770),
            rom: filled(&image, 0x8000),
            ram: vec![0; model.ram().len()],
            drq_nmi: false,
        }
    }

    #[inline(always)]
    fn ram_index(&self, access: CartridgeAccess) -> Option<usize> {
        let ram = self.model.ram();
        (access.select == Select::ROM { qa: false } && ram.contains(&access.offset)).then(|| access.offset - ram.start)
    }

    pub fn read(&mut self, access: CartridgeAccess) -> Option<u8> {
        if access.select == Select::Fred && access.offset & 0xFC == 0xC4 {
            return Some(self.fdc.read((access.offset & 3) as u16));
        }
        self.peek(access)
    }

    pub fn peek(&self, access: CartridgeAccess) -> Option<u8> {
        match access.select {
            Select::ROM { qa } => Some(match self.ram_index(access) {
                Some(i) => self.ram[i],
                None => self.rom[(if qa { 0x4000 } else { 0 }) | (access.offset & 0x3FFF)],
            }),
            Select::Fred if access.offset & 0xFC == 0xC4 => Some(self.fdc.peek((access.offset & 3) as u16)),
            _ => None,
        }
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match access.select {
            Select::ROM { .. } => {
                if let Some(i) = self.ram_index(access) {
                    self.ram[i] = value;
                }
            }
            Select::Fred => match access.offset & 0xFC {
                0xC0 => {
                    if self.model == Model::Pegasus400 {
                        self.drq_nmi = value & 0x10 != 0;
                        // Bit 5 is head load here, not reset.
                        self.fdc.write_control(value | 0x20, ControlLayout::Acorn1770);
                    } else {
                        self.fdc.write_control(value, ControlLayout::Acorn1770);
                    }
                }
                0xC4 => self.fdc.write((access.offset & 3) as u16, value),
                _ => {}
            },
            _ => {}
        }
    }

    #[inline(always)]
    pub fn nmi(&self) -> bool {
        match self.model {
            Model::AP34 => false,
            Model::Pegasus400 => self.drq_nmi && self.fdc.drq(),
            Model::SolidiskEFS => self.fdc.drq(),
        }
    }

    #[inline(always)]
    pub fn irq(&self) -> bool {
        self.model == Model::SolidiskEFS && self.fdc.intrq()
    }

    pub fn reset(&mut self, power_on: bool) {
        if power_on {
            self.fdc.power_on_reset();
            self.drq_nmi = false;
            if self.model == Model::Pegasus400 {
                self.fdc.write_control(0x20, ControlLayout::Acorn1770);
            }
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::DiscCartridge(Payload {
            value: DiscCartridgeState { fdc: self.fdc.state(), ram: self.ram.clone(), drq_nmi: self.drq_nmi },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::DiscCartridge(Payload { value: s }) = state else { return };
        self.fdc.restore(&s.fdc);
        if s.ram.len() == self.ram.len() {
            self.ram.clone_from(&s.ram);
        }
        self.drq_nmi = s.drq_nmi;
    }
}
