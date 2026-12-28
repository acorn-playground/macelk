//! The expansion bus: what plugs into the Electron's expansion port (the Plus 1, the Plus 3 and others), and the cartridges
//! that plug into a Plus 1's slots.
//!
//! As in MAME's electron/exp.h (Nigel Barnes, BSD-3-Clause), every device sees the accesses it might decode, and several
//! can answer a read: their answers are ANDed, as on the open collector bus. A read nobody answers leaves the data bus as
//! it was (the last byte the CPU fetched), as on a real Electron.
//!
//! Devices see: paged ROM (&8000-&BFFF) while an external page is selected (0-7 or 12-15: the ULA keeps 8-11 for the
//! keyboard and BASIC), with the page; FRED (&FCxx) and JIM (&FDxx).

use serde::{Deserialize, Serialize};

use super::{
    BatteryBackedRAMCartridge, ClickCartridge, DiscCartridge, ElkSDCartridge, FirstByteJoystick, FirstBytePrinter,
    MegaGamesCartridge, Plus1, Plus3, QuarterMegRAMCartridge, ROMBox, StopPress64Cartridge, TubeCartridge,
};
use crate::audio::{SN76489, SoundMixer, sn76489};
use crate::discs::wd1770::WD1770;
use crate::state::Data;
use crate::state::device_state::DeviceState;
use crate::state::swift::Payload;

/// ANDs two answers to a read.
#[inline(always)]
pub(crate) fn and(a: Option<u8>, b: Option<u8>) -> Option<u8> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a & b),
        (a, None) => a,
        (None, b) => b,
    }
}

/// `image`'s first `size` bytes, filled up with &FF.
pub(crate) fn filled(image: &[u8], size: usize) -> Vec<u8> {
    let mut bytes = image[..image.len().min(size)].to_vec();
    bytes.resize(size, 0xFF);
    bytes
}

// MARK: The expansion port

/// Everything plugged into the expansion port. (Where order matters, as in save states, it's the order here.)
#[derive(Default)]
pub struct Expansions {
    pub plus1: Option<Box<Plus1>>,
    pub plus3: Option<Box<Plus3>>,
    pub joystick: Option<FirstByteJoystick>,
    pub printer: Option<FirstBytePrinter>,
    pub rom_box: Option<Box<ROMBox>>,
}

impl Expansions {
    /// A read: None leaves the bus alone. `page` is the paged ROM selected.
    pub fn read(&mut self, address: u16, page: u8) -> Option<u8> {
        let mut data = self.plus1.as_mut().and_then(|d| d.read(address, page));
        data = and(data, self.plus3.as_mut().and_then(|d| d.read(address, page)));
        data = and(data, self.joystick.as_ref().and_then(|d| d.read(address)));
        data = and(data, self.printer.as_ref().and_then(|d| d.read(address)));
        and(data, self.rom_box.as_ref().and_then(|d| d.read(address, page)))
    }

    /// A read for the debugger: no side effects.
    pub fn peek(&self, address: u16, page: u8) -> Option<u8> {
        let mut data = self.plus1.as_ref().and_then(|d| d.peek(address, page));
        data = and(data, self.plus3.as_ref().and_then(|d| d.peek(address, page)));
        data = and(data, self.joystick.as_ref().and_then(|d| d.read(address)));
        data = and(data, self.printer.as_ref().and_then(|d| d.read(address)));
        and(data, self.rom_box.as_ref().and_then(|d| d.read(address, page)))
    }

    /// (What's sent to the printer ports the machine notices for itself.)
    pub fn write(&mut self, address: u16, value: u8, page: u8) {
        if let Some(d) = &mut self.plus1 {
            d.write(address, value, page);
        }
        if let Some(d) = &mut self.plus3 {
            d.write(address, value, page);
        }
        if let Some(d) = &mut self.rom_box {
            d.write(address, value, page);
        }
    }

    /// A microsecond has passed (1MHz, every other machine cycle). Returns IRQ and NMI.
    #[inline(always)]
    pub fn tick(&mut self) -> (bool, bool) {
        let (mut irq, mut nmi) = (false, false);
        if let Some(d) = &mut self.plus1 {
            d.tick();
            irq |= d.irq();
            nmi |= d.nmi();
        }
        if let Some(d) = &mut self.plus3 {
            d.fdc.tick();
            nmi |= d.fdc.nmi();
        }
        (irq, nmi)
    }

    /// The reset line: BREAK, or power on.
    pub fn reset(&mut self, power_on: bool) {
        if let Some(d) = &mut self.plus1 {
            d.reset(power_on);
        }
        if let Some(d) = &mut self.plus3 {
            d.reset(power_on);
        }
    }

    /// What they add to the sound, sampled at 250kHz (0 to 1 is full scale).
    #[inline(always)]
    pub fn sound_level(&self) -> f32 {
        self.plus1.as_ref().map_or(0.0, |d| d.sound_level())
    }

    /// Every disc controller, the machine's own (the Plus 3's, or the first disc cartridge's) first.
    fn disk_controllers(&mut self) -> impl Iterator<Item = &mut WD1770> {
        let plus3 = self.plus3.as_mut().map(|d| &mut d.fdc);
        let cartridges = self.plus1.iter_mut().flat_map(|d| d.slots.iter_mut()).filter_map(|slot| match slot {
            Some(Cartridge::Disc(d)) => Some(&mut d.fdc),
            _ => None,
        });
        plus3.into_iter().chain(cartridges)
    }

    /// The disc controller: the Plus 3's, or a disc cartridge's (the first, if there are two).
    pub fn disk_controller_mut(&mut self) -> Option<&mut WD1770> {
        self.disk_controllers().next()
    }

    pub fn disk_controller(&self) -> Option<&WD1770> {
        if let Some(plus3) = &self.plus3 {
            return Some(&plus3.fdc);
        }
        self.plus1.as_ref()?.slots.iter().find_map(|slot| match slot {
            Some(Cartridge::Disc(d)) => Some(&d.fdc),
            _ => None,
        })
    }

    /// Whether there are any drives' noises to collect.
    #[inline(always)]
    pub(crate) fn has_disk_controller(&self) -> bool {
        self.plus3.is_some() || self.plus1.as_ref().is_some_and(|d| d.has_disc_cartridge)
    }

    /// Passes on what the machine's drives have done since last time (number, event, whether there's a disc in).
    pub(crate) fn drain_drive_events(
        &mut self,
        mut heard: impl FnMut(usize, crate::discs::disc_drive::DriveEvent, bool),
    ) {
        for (index, fdc) in self.disk_controllers().enumerate() {
            for (number, drive) in fdc.drives.iter_mut().enumerate() {
                let events = drive.take_events();
                if index == 0 {
                    let has_disc = drive.disc().is_some();
                    events.into_iter().for_each(|event| heard(number, event, has_disc));
                }
            }
        }
    }

    // MARK: State

    /// Everything that changes as they run, for save states and rewind: one state for each that's fitted.
    pub fn saved_state(&self) -> Vec<DeviceState> {
        let mut states = Vec::new();
        states.extend(self.plus1.as_ref().map(|d| d.saved_state()));
        states.extend(self.plus3.as_ref().map(|d| d.saved_state()));
        states.extend(self.joystick.as_ref().map(|d| d.saved_state()));
        states.extend(self.printer.as_ref().map(|_| DeviceState::None {}));
        states.extend(self.rom_box.as_ref().map(|d| d.saved_state()));
        states
    }

    pub fn count(&self) -> usize {
        self.plus1.is_some() as usize
            + self.plus3.is_some() as usize
            + self.joystick.is_some() as usize
            + self.printer.is_some() as usize
            + self.rom_box.is_some() as usize
    }

    /// Restores what `saved_state` gave (from the same expansions).
    pub fn restore(&mut self, states: &[DeviceState]) {
        let mut states = states.iter();
        if let Some(d) = &mut self.plus1 {
            states.next().inspect(|s| d.restore(s));
        }
        if let Some(d) = &mut self.plus3 {
            states.next().inspect(|s| d.restore(s));
        }
        if let Some(d) = &mut self.joystick {
            states.next().inspect(|s| d.restore(s));
        }
        if self.printer.is_some() {
            states.next();
        }
        if let Some(d) = &mut self.rom_box {
            states.next().inspect(|s| d.restore(s));
        }
    }
}

// MARK: Cartridges

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    /// The slot's own ROM pages (0 and 1 for the Plus 1's rear slot, 2 and 3 for the front): `qa` is the page's low bit.
    ROM { qa: bool },
    /// Page 13, shared by both slots (OE2).
    Page13,
    /// FRED, &FC00-&FCFF.
    Fred,
    /// JIM, &FD00-&FDFF.
    Jim,
}

/// How a cartridge is being addressed, as the slot's lines say (MAME's infc, infd, romqa, oe and oe2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CartridgeAccess {
    pub select: Select,
    /// The offset: 14 bits in a ROM page, 8 in FRED or JIM.
    pub offset: usize,
}

impl CartridgeAccess {
    pub fn new(select: Select, offset: usize) -> Self {
        CartridgeAccess { select, offset }
    }
}

/// Something in a cartridge slot.
pub enum Cartridge {
    ROM(ROMCartridge),
    SoundExpansion(SoundExpansion),
    BatteryBackedRAM(BatteryBackedRAMCartridge),
    QuarterMegRAM(QuarterMegRAMCartridge),
    Tube(Box<TubeCartridge>),
    Disc(Box<DiscCartridge>),
    MegaGames(MegaGamesCartridge),
    StopPress64(StopPress64Cartridge),
    Click(Box<ClickCartridge>),
    ElkSD(Box<ElkSDCartridge>),
}

impl Cartridge {
    pub fn name(&self) -> &str {
        match self {
            Self::ROM(c) => &c.name,
            Self::SoundExpansion(_) => "Sound Expansion",
            Self::BatteryBackedRAM(_) => "Advanced Battery-backed RAM",
            Self::QuarterMegRAM(_) => "Advanced Quarter Meg RAM",
            Self::Tube(_) => "Tube Interface",
            Self::Disc(c) => c.model.display_name(),
            Self::MegaGames(_) => "Mega Games Cartridge",
            Self::StopPress64(_) => "Stop Press 64",
            Self::Click(_) => "Click",
            Self::ElkSD(_) => "ElkSD-Plus 1",
        }
    }

    pub fn read(&mut self, access: CartridgeAccess) -> Option<u8> {
        match self {
            Self::ROM(c) => c.read(access),
            Self::SoundExpansion(c) => c.read(access),
            Self::BatteryBackedRAM(c) => c.read(access),
            Self::QuarterMegRAM(c) => c.read(access),
            Self::Tube(c) => c.read(access),
            Self::Disc(c) => c.read(access),
            Self::MegaGames(c) => c.read(access),
            Self::StopPress64(c) => c.read(access),
            Self::Click(c) => c.read(access),
            Self::ElkSD(c) => c.read(access),
        }
    }

    /// A read for the debugger: no side effects. (Those that don't say see only their ROM pages.)
    pub fn peek(&self, access: CartridgeAccess) -> Option<u8> {
        let is_rom = matches!(access.select, Select::ROM { .. } | Select::Page13);
        match self {
            Self::ROM(c) if is_rom => c.read(access),
            Self::SoundExpansion(c) if is_rom => c.read(access),
            Self::BatteryBackedRAM(c) if is_rom => c.read(access),
            Self::QuarterMegRAM(c) if is_rom => c.read(access),
            Self::Tube(c) => c.peek(access),
            Self::Disc(c) => c.peek(access),
            Self::MegaGames(c) if is_rom => c.read(access),
            Self::StopPress64(c) if is_rom => c.read(access),
            Self::Click(c) => c.peek(access),
            Self::ElkSD(c) => c.read(access),
            _ => None,
        }
    }

    pub fn write(&mut self, access: CartridgeAccess, value: u8) {
        match self {
            Self::ROM(_) => {}
            Self::SoundExpansion(c) => c.write(access, value),
            Self::BatteryBackedRAM(c) => c.write(access, value),
            Self::QuarterMegRAM(c) => c.write(access, value),
            Self::Tube(c) => c.write(access, value),
            Self::Disc(c) => c.write(access, value),
            Self::MegaGames(c) => c.write(access, value),
            Self::StopPress64(c) => c.write(access, value),
            Self::Click(c) => c.write(access, value),
            Self::ElkSD(c) => c.write(access, value),
        }
    }

    #[inline]
    pub fn tick(&mut self) {
        match self {
            Self::SoundExpansion(c) => c.tick(),
            Self::BatteryBackedRAM(c) => c.tick(),
            Self::Tube(c) => c.tick(),
            Self::Disc(c) => c.fdc.tick(),
            Self::Click(c) => c.tick(),
            Self::ElkSD(c) => c.tick(),
            Self::ROM(_) | Self::QuarterMegRAM(_) | Self::MegaGames(_) | Self::StopPress64(_) => {}
        }
    }

    #[inline]
    pub fn irq(&self) -> bool {
        match self {
            Self::Tube(c) => c.irq(),
            Self::Disc(c) => c.irq(),
            Self::Click(c) => c.irq(),
            _ => false,
        }
    }

    #[inline]
    pub fn nmi(&self) -> bool {
        match self {
            Self::Disc(c) => c.nmi(),
            _ => false,
        }
    }

    pub fn reset(&mut self, power_on: bool) {
        match self {
            Self::SoundExpansion(c) => c.reset(power_on),
            Self::QuarterMegRAM(c) => c.reset(power_on),
            Self::Tube(c) => c.reset(power_on),
            Self::Disc(c) => c.reset(power_on),
            Self::MegaGames(c) => c.reset(),
            Self::StopPress64(c) => c.reset(power_on),
            Self::Click(c) => c.reset(),
            Self::ElkSD(c) => c.reset(power_on),
            Self::ROM(_) | Self::BatteryBackedRAM(_) => {}
        }
    }

    #[inline]
    pub fn sound_level(&self) -> f32 {
        match self {
            Self::SoundExpansion(c) => c.sound_level(),
            _ => 0.0,
        }
    }

    pub fn saved_state(&self) -> DeviceState {
        match self {
            Self::ROM(_) => DeviceState::None {},
            Self::SoundExpansion(c) => c.saved_state(),
            Self::BatteryBackedRAM(c) => c.saved_state(),
            Self::QuarterMegRAM(c) => c.saved_state(),
            Self::Tube(c) => c.saved_state(),
            Self::Disc(c) => c.saved_state(),
            Self::MegaGames(c) => c.saved_state(),
            Self::StopPress64(c) => c.saved_state(),
            Self::Click(c) => c.saved_state(),
            Self::ElkSD(c) => c.saved_state(),
        }
    }

    pub fn restore(&mut self, state: &DeviceState) {
        match self {
            Self::ROM(_) => {}
            Self::SoundExpansion(c) => c.restore(state),
            Self::BatteryBackedRAM(c) => c.restore(state),
            Self::QuarterMegRAM(c) => c.restore(state),
            Self::Tube(c) => c.restore(state),
            Self::Disc(c) => c.restore(state),
            Self::MegaGames(c) => c.restore(state),
            Self::StopPress64(c) => c.restore(state),
            Self::Click(c) => c.restore(state),
            Self::ElkSD(c) => c.restore(state),
        }
    }

    /// The RAM a battery keeps, if it's changed (and writes have stopped for a moment) since this was last asked.
    pub(crate) fn take_changed_ram(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::BatteryBackedRAM(c) => c.changed.take(),
            Self::Click(c) => c.changed.take(),
            _ => None,
        }
    }
}

/// A plain ROM cartridge: one or two 16K ROMs, in the slot's two pages (an 8K ROM appears twice in its page). Some games
/// came as two ROMs, a "lower" for the even page and an "upper" for the odd.
pub struct ROMCartridge {
    pub name: String,
    lower: Vec<u8>,
    upper: Vec<u8>,
}

impl ROMCartridge {
    /// `image`: 8K or 16K (in both pages, as MAME treats a single ROM), or 32K (lower then upper).
    pub fn single(name: &str, image: &[u8]) -> Self {
        let mut lower = Self::pad(image);
        let upper = if lower.len() >= 0x8000 { lower.split_off(0x4000) } else { lower.clone() };
        ROMCartridge { name: name.to_owned(), lower, upper }
    }

    pub fn pair(name: &str, lower: Option<&[u8]>, upper: Option<&[u8]>) -> Self {
        let half = |image: Option<&[u8]>| image.map_or_else(|| vec![0xFF; 0x4000], Self::pad);
        ROMCartridge { name: name.to_owned(), lower: half(lower), upper: half(upper) }
    }

    /// Pads or mirrors to 16K (or 32K).
    pub(crate) fn pad(image: &[u8]) -> Vec<u8> {
        if image.len() >= 0x8000 {
            return image[..0x8000].to_vec();
        }
        if image.len() > 0x2000 {
            return filled(image, image.len().max(0x4000));
        }
        // 8K or less: mirrored.
        filled(image, 0x2000).repeat(2)
    }

    pub fn read(&self, access: CartridgeAccess) -> Option<u8> {
        let Select::ROM { qa } = access.select else { return None };
        Some((if qa { &self.upper } else { &self.lower })[access.offset & 0x3FFF])
    }
}

/// The Complex Software Systems Sound Expansion (version 3): an SN76489 at 4MHz written through &FC98 (the byte) and &FC99
/// (bit 0's rising edge writes it), and its ROM (8K) and 8K of RAM in page 13. As MAME's sndexp3 (Nigel Barnes,
/// BSD-3-Clause).
pub struct SoundExpansion {
    rom: Vec<u8>,
    ram: Vec<u8>,
    chip: SN76489,
    latch: u8,
    strobe: bool,
    pending_write: bool,
    phase: u8,
    output: sn76489::Output,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundExpansionState {
    ram: Data,
    chip: SN76489,
    latch: u8,
    strobe: bool,
    pending_write: bool,
    phase: u8,
    output: sn76489::Output,
}

impl SoundExpansion {
    pub fn new(rom: &[u8]) -> Self {
        SoundExpansion {
            rom: filled(rom, 0x2000),
            ram: vec![0; 0x2000],
            chip: SN76489::new(false),
            latch: 0,
            strobe: false,
            pending_write: false,
            phase: 0,
            output: Default::default(),
        }
    }

    fn read(&self, access: CartridgeAccess) -> Option<u8> {
        if access.select != Select::Page13 {
            return None;
        }
        let offset = access.offset & 0x3FFF;
        Some(if offset < 0x2000 { self.rom[offset] } else { self.ram[offset & 0x1FFF] })
    }

    fn write(&mut self, access: CartridgeAccess, value: u8) {
        match access.select {
            Select::Fred => match access.offset & 0xFF {
                0x98 => self.latch = value,
                0x99 => {
                    if value & 1 != 0 && !self.strobe {
                        self.pending_write = true;
                    }
                    self.strobe = value & 1 != 0;
                }
                _ => {}
            },
            Select::Page13 => {
                let offset = access.offset & 0x3FFF;
                if offset >= 0x2000 {
                    self.ram[offset & 0x1FFF] = value;
                }
            }
            _ => {}
        }
    }

    /// The chip runs at 250kHz (4MHz / 16): every 4 microseconds.
    #[inline]
    fn tick(&mut self) {
        self.phase += 1;
        if self.phase == 4 {
            self.phase = 0;
            self.output = self.chip.update(self.pending_write, self.latch);
            self.pending_write = false;
        }
    }

    fn reset(&mut self, power_on: bool) {
        if power_on {
            self.chip = SN76489::new(false);
            self.ram.fill(0);
        }
    }

    fn sound_level(&self) -> f32 {
        SoundMixer::level(&self.output)
    }

    fn saved_state(&self) -> DeviceState {
        DeviceState::SoundExpansion(Payload {
            value: SoundExpansionState {
                ram: self.ram.clone().into(),
                chip: self.chip.clone(),
                latch: self.latch,
                strobe: self.strobe,
                pending_write: self.pending_write,
                phase: self.phase,
                output: self.output,
            },
        })
    }

    fn restore(&mut self, state: &DeviceState) {
        let DeviceState::SoundExpansion(Payload { value: s }) = state else { return };
        self.ram = s.ram.0.clone();
        self.ram.resize(0x2000, 0);
        self.chip = s.chip.clone();
        self.latch = s.latch;
        self.strobe = s.strobe;
        self.pending_write = s.pending_write;
        self.phase = s.phase & 3;
        self.output = s.output;
    }
}
