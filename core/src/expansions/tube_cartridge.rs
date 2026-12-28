//! Acorn's Tube interface cartridge, with a 6502 Second Processor on its Tube: the cartridge's Tube ULA answers at
//! &FCE0-&FCEF (the BBC Micro's &FEE0-&FEE7, twice), and its 8K ROM, the Electron's Tube host code (Acorn's Tube host 1.21,
//! elk-tube-1.21.rom, which isn't bundled), is in page 13. As MAME's electron/cart/tube.cpp (Nigel Barnes, BSD-3-Clause).
//!
//! The Second Processor is MacBeeb's (after b2's): a 3MHz 65C02 with 64K, booting from its Tube OS ROM (Tube 1.10).

use serde::{Deserialize, Serialize};

use super::expansion::{CartridgeAccess, Select, filled};
use crate::cpu::{BusAccess, M6502, Variant};
use crate::devices::Tube;
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;
use crate::state::{Data, M6502Snapshot};

/// The Tube's lines to the parasite's CPU.
const TUBE_IRQ: u8 = 1 << 0;

/// The 6502 Second Processor: a 3MHz 65C02 with 64K of RAM. At power on and reset it's in boot mode, where reads of
/// &F000-&FFFF come from its ROM (writes still go to RAM), until it first touches the Tube's registers at &FEF0-&FEF7.
/// (MacBeeb's SecondProcessor, after b2's.)
pub struct SecondProcessor {
    pub cpu: M6502,
    ram: Box<[u8; 0x10000]>,
    /// 4K; the 2K ROM at the top (&F800-&FFFF).
    rom: Box<[u8; 0x1000]>,
    boot_mode: bool,
}

impl SecondProcessor {
    fn new(rom_image: &[u8]) -> Self {
        let image = &rom_image[..rom_image.len().min(0x1000)];
        let mut rom = Box::new([0; 0x1000]);
        rom[0x1000 - image.len()..].copy_from_slice(image);
        let mut cpu = M6502::new(Variant::Rockwell);
        cpu.reset();
        SecondProcessor { cpu, ram: Box::new([0; 0x10000]), rom, boot_mode: true }
    }

    #[inline(always)]
    pub fn peek(&self, address: u16) -> u8 {
        if self.boot_mode && address >= 0xF000 {
            self.rom[(address & 0xFFF) as usize]
        } else {
            self.ram[address as usize]
        }
    }

    fn reset(&mut self) {
        self.cpu.reset();
        self.boot_mode = true;
    }

    /// Runs one parasite cycle.
    #[inline(always)]
    fn step(&mut self, tube: &mut Tube) {
        self.cpu.tick();
        if tube.tube_reset_requested() {
            tube.reset();
        }
        if tube.parasite_reset_requested() {
            self.reset();
        }
        self.cpu.set_irq(TUBE_IRQ, tube.parasite_irq());
        self.cpu.set_nmi(TUBE_IRQ, tube.parasite_nmi());

        let address = self.cpu.abus;
        if address & 0xFFF0 == 0xFEF0 {
            if self.cpu.access == BusAccess::Write {
                tube.parasite_write(address, self.cpu.dbus);
            } else {
                self.cpu.dbus = tube.parasite_read(address);
            }
            self.boot_mode = false;
        } else if self.cpu.access == BusAccess::Write {
            self.ram[address as usize] = self.cpu.dbus;
        } else {
            self.cpu.dbus = self.peek(address);
        }
    }
}

pub struct TubeCartridge {
    /// The Tube host code, 8K, in page 13 (an empty socket reads &FF).
    host_rom: Vec<u8>,
    pub tube: Tube,
    pub parasite: SecondProcessor,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TubeState {
    tube: Tube,
    cpu: M6502Snapshot,
    ram: Data,
    boot_mode: bool,
}

impl TubeCartridge {
    /// `host_rom`: the Electron Tube host ROM; `client_rom`: the Second Processor's (Tube 1.10, 2K).
    pub fn new(host_rom: Option<&[u8]>, client_rom: &[u8]) -> Self {
        TubeCartridge {
            host_rom: filled(host_rom.unwrap_or(&[]), 0x2000),
            tube: Tube::default(),
            parasite: SecondProcessor::new(client_rom),
        }
    }

    fn is_register(access: CartridgeAccess) -> bool {
        access.select == Select::Fred && (0xE0..0xF0).contains(&(access.offset & 0xFF))
    }

    pub fn read(&mut self, access: CartridgeAccess) -> Option<u8> {
        if Self::is_register(access) {
            return Some(self.tube.host_read((access.offset & 7) as u16));
        }
        self.peek(access)
    }

    pub fn peek(&self, access: CartridgeAccess) -> Option<u8> {
        if Self::is_register(access) {
            return Some(self.tube.host_peek((access.offset & 7) as u16));
        }
        (access.select == Select::Page13).then(|| self.host_rom[access.offset & 0x1FFF])
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        if Self::is_register(access) {
            self.tube.host_write((access.offset & 7) as u16, value);
        }
    }

    /// A microsecond: three of the Second Processor's cycles.
    pub fn tick(&mut self) {
        for _ in 0..3 {
            self.parasite.step(&mut self.tube);
        }
    }

    pub fn irq(&self) -> bool {
        self.tube.host_irq()
    }

    pub fn reset(&mut self, power_on: bool) {
        self.tube.reset();
        self.parasite.reset();
        if power_on {
            self.parasite.ram.fill(0);
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        DeviceState::Tube(Payload {
            value: TubeState {
                tube: self.tube.clone(),
                cpu: self.parasite.cpu.snapshot(),
                ram: self.parasite.ram[..].into(),
                boot_mode: self.parasite.boot_mode,
            },
        })
    }

    pub fn restore(&mut self, state: &DeviceState) {
        let DeviceState::Tube(Payload { value: s }) = state else { return };
        if s.ram.len() != 0x10000 || !s.cpu.is_valid() || !s.tube.is_valid() {
            return;
        }
        self.tube = s.tube.clone();
        self.parasite.cpu.restore(&s.cpu);
        self.parasite.ram.copy_from_slice(&s.ram);
        self.parasite.boot_mode = s.boot_mode;
    }
}
