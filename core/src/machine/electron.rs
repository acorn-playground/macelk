//! The Acorn Electron: a 6502, the ULA, 32K of RAM, the OS and BASIC ROMs, and whatever is plugged into the expansion port.
//!
//! The machine runs in 2MHz cycles. The CPU's clock is the ULA's to give:
//!
//! - ROM (the OS, BASIC, paged ROMs) runs at 2MHz.
//! - RAM, the keyboard (paged ROM pages 8 and 9) and I/O (&FC00-&FEFF) run at 1MHz: the ULA stretches the cycle to the next
//!   1MHz boundary, so an access takes 2 or 3 cycles depending on when it starts.
//! - In the 80 column modes (0-3) a RAM access waits while the ULA is fetching pixels (the first 80 cycles of each line with
//!   pixels): up to 40us.
//!
//! That's ElectronULA.vhd's clock enable logic, and the stretching is done as MacBeeb does the BBC Micro's 1MHz bus: the
//! CPU's tick puts the address out, and the access happens on the cycle the clock comes back.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::configuration::{
    CartridgeKind, Configuration, DiscFilingSystem, JoystickInterface, MemoryUpgrade, PrinterInterface, ROMSet,
};
use super::input::{IdleWatch, KeyEvent, Paste};
use super::ula::ElectronULA;
use crate::audio::{DiscDriveNoise, DiscDriveSounds, SampleRing, SoundMixer};
use crate::cpu::{BusAccess, M6502, Variant};
use crate::debug::Debugger;
use crate::devices::{DateParts, SDCardStorage};
use crate::discs::disc::Disc;
use crate::discs::disc_drive::DiscDrive;
use crate::discs::wd1770::WD1770;
use crate::expansions::plus3::PagedROM;
use crate::expansions::{
    BatteryBackedRAMCartridge, Cartridge, ClickCartridge, DiscCartridge, ElkSDCartridge, Expansions, FirstByteJoystick,
    FirstBytePrinter, MegaGamesCartridge, Plus1, Plus3, QuarterMegRAMCartridge, ROMBox, ROMCartridge, SoundExpansion,
    StopPress64Cartridge, TubeCartridge,
};
use crate::state::rewinder::{Input, Rewinder};
use crate::tape::{Tape, TapeRecorder};
use crate::video::{TVOutput, VideoUnit};

pub mod irq_device {
    pub const ULA: u8 = 1 << 0;
    pub const EXPANSION: u8 = 1 << 1;
}

pub mod nmi_device {
    pub const EXPANSION: u8 = 1 << 0;
}

/// Key events are applied every 0.5ms, on absolute cycle counts, so how a run is divided up doesn't matter (for replay).
pub(crate) const REPLAY_CHUNK: u64 = 1000;

/// MAME's recordings are quiet: this puts a step's click about level with the Electron's own beep.
const DISC_NOISE_GAIN: f32 = 2.0;

/// Something the machine did that the world outside may want to know of (see `Electron::set_listening`), and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostEvent {
    pub cycle: u64,
    pub kind: HostEventKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostEventKind {
    /// A byte sent to the printer: the Plus 1's, First Byte's, or (at the same address) both.
    Printed(u8),
    /// The cassette motor switched on or off.
    CassetteMotor(bool),
}

/// Lights on the keyboard and the peripherals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lights {
    pub caps_lock: bool,
    pub cassette_motor: bool,
    pub disc: bool,
}

pub struct Electron {
    configuration: Configuration,

    // Hardware
    pub cpu: M6502,
    pub ula: ElectronULA,

    /// The 32K the ULA shows the screen from.
    pub(crate) ram: Box<[u8; 0x8000]>,
    /// The Turbo board's or the Master RAM Board's own RAM (32K).
    pub(crate) fast_ram: Box<[u8; 0x8000]>,
    pub(crate) os: Box<[u8; 0x4000]>,
    basic: Box<[u8; 0x4000]>,

    /// The bottom of RAM that's fast (0 if none), and whether the Master RAM Board shadows the rest.
    pub(crate) fast_below: u16,
    pub(crate) shadowing: bool,
    /// The Master RAM Board is switched in (&FC7F bit 7 clear).
    pub(crate) mrb_mapped: bool,
    /// The last opcode came from the OS's VDU drivers (&C000-&DFFF), which the Master RAM Board lets at the screen.
    pub(crate) in_vdu_drivers: bool,

    pub expansions: Expansions,

    // Time
    pub(crate) cycles: u64,
    /// The CPU's clock is stopped, waiting for a 1MHz access.
    pub(crate) stalled: bool,
    pub(crate) stall_for_ram: bool,

    // Video and sound
    /// (Shared with the host, which locks it to look at the picture.)
    pub tv: Option<Arc<Mutex<TVOutput>>>,
    pub(crate) unit: VideoUnit,

    mixer: Option<SoundMixer>,
    /// The disc drives' noises (None: silent), mixed in while audio is attached. Not saved: they don't change what the
    /// machine does.
    disc_drive_sounds: Option<Arc<DiscDriveSounds>>,
    disc_noises: [DiscDriveNoise; 2],
    disc_noise_step: f64,
    sample_ring: Option<Arc<SampleRing>>,
    /// When set, every sample is written here too (for recording).
    pub recording_audio: Option<Arc<SampleRing>>,

    // Input
    /// Keys down, per column (bits 0-3).
    pub(crate) key_columns: [u8; 14],
    pub(crate) key_events: VecDeque<KeyEvent>,
    pub(crate) break_held: bool,

    // Cassette
    pub(crate) tape: Option<Tape>,
    pub(crate) last_motor: bool,
    /// Records what's saved to tape, while set.
    tape_recorder: Option<Arc<Mutex<TapeRecorder>>>,

    // What the host's told of
    listening: bool,
    host_events: Vec<HostEvent>,

    /// Rewind history, if it's being kept (see `enable_rewind`), and whether it's being replayed, when nothing's recorded.
    pub(crate) rewinder: Option<Box<Rewinder>>,
    pub(crate) replaying: bool,

    // Hooks
    pub(crate) stop_requested: bool,
    pub(crate) opcode_hooks: bool,
    pub(crate) debugger: Option<Box<Debugger>>,
    /// Set while the debugger wants to see every bus access.
    pub(crate) debug_hooks: bool,
    pub(crate) paste: Option<Paste>,
    pub(crate) watch_address: Option<u16>,
    pub(crate) reached_watch_address: bool,
    pub(crate) idle: IdleWatch,
    pub(crate) last_field_count: i64,
    /// Characters written through WRCHV, when capturing.
    pub(crate) captured_output: Vec<u8>,
    pub(crate) capture_output: bool,
}

impl Electron {
    // MARK: Init

    /// `now` is the date and time a Click cartridge's clock starts at.
    pub fn new(configuration: Configuration, now: &DateParts) -> Self {
        let roms = &configuration.roms;
        let memory = configuration.memory;
        let os = roms.mrb_os.as_ref().filter(|_| memory.uses_master_ram_board()).unwrap_or(&roms.os);
        let (fast_below, shadowing) = match memory {
            MemoryUpgrade::None => (0, false),
            MemoryUpgrade::Turbo => (0x2000, false),
            MemoryUpgrade::MasterRAMBoardTurbo => (0x3000, false),
            MemoryUpgrade::MasterRAMBoardShadow => (0x3000, true),
        };

        let mut machine = Electron {
            cpu: M6502::new(Variant::Nmos),
            ula: ElectronULA::default(),
            ram: Box::new([0; 0x8000]),
            fast_ram: Box::new([0; 0x8000]),
            os: rom_page(os),
            basic: rom_page(&roms.basic),
            fast_below,
            shadowing,
            mrb_mapped: true,
            in_vdu_drivers: false,
            expansions: make_expansions(&configuration, now),
            configuration,
            cycles: 0,
            stalled: false,
            stall_for_ram: false,
            tv: None,
            unit: VideoUnit::default(),
            mixer: None,
            disc_drive_sounds: None,
            disc_noises: Default::default(),
            disc_noise_step: 0.0,
            sample_ring: None,
            recording_audio: None,
            key_columns: [0; 14],
            key_events: VecDeque::new(),
            break_held: false,
            tape: None,
            last_motor: false,
            tape_recorder: None,
            listening: false,
            host_events: Vec::new(),
            rewinder: None,
            replaying: false,
            stop_requested: false,
            opcode_hooks: false,
            debugger: None,
            debug_hooks: false,
            paste: None,
            watch_address: None,
            reached_watch_address: false,
            idle: IdleWatch::default(),
            last_field_count: 0,
            captured_output: Vec::new(),
            capture_output: false,
        };
        machine.power_on();
        machine
    }

    /// Power on: everything reset, RAM cleared.
    pub fn power_on(&mut self) {
        self.keyframe();
        self.ram.fill(0);
        self.fast_ram.fill(0);
        self.ula.power_on();
        self.mrb_mapped = true;
        self.in_vdu_drivers = false;
        self.stalled = false;
        self.expansions.reset(true);
        self.cpu.reset();
    }

    /// BREAK: the CPU and the expansions are reset; the ULA and RAM aren't.
    pub fn reset(&mut self) {
        self.stalled = false;
        self.expansions.reset(false);
        self.cpu.reset();
    }

    pub fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    /// 2MHz cycles since power on.
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    // MARK: Memory

    /// Where a RAM access goes: the main RAM (which the ULA shows) or the upgrade's.
    #[inline(always)]
    fn is_fast(&self, address: u16) -> bool {
        // (With no upgrade, `fast_below` is 0 and nothing's shadowed.)
        if !self.mrb_mapped && self.configuration.memory != MemoryUpgrade::Turbo {
            return false;
        }
        address < self.fast_below || self.shadowing && !self.in_vdu_drivers
    }

    #[inline(always)]
    fn read_ram(&self, address: u16) -> u8 {
        (if self.is_fast(address) { &self.fast_ram } else { &self.ram })[(address & 0x7FFF) as usize]
    }

    #[inline(always)]
    fn write_ram(&mut self, address: u16, value: u8) {
        (if self.is_fast(address) { &mut self.fast_ram } else { &mut self.ram })[(address & 0x7FFF) as usize] = value;
    }

    /// Reads memory as the CPU would, without side effects (for the debugger and agents).
    pub fn peek(&self, address: u16) -> u8 {
        let page = self.ula.rom_page();
        match address {
            0..0x8000 => self.read_ram(address),
            0x8000..0xC000 => match self.read_internal_page(address) {
                Some(data) => data,
                None => self.expansions.peek(address, page).unwrap_or(0xFF),
            },
            0xFC00..0xFE00 => self.expansions.peek(address, page).unwrap_or(0xFF),
            0xFE00..0xFF00 => self.ula.peek(address),
            _ => self.os[(address & 0x3FFF) as usize],
        }
    }

    /// Writes RAM as the CPU would (anything else is left alone).
    pub fn poke(&mut self, address: u16, value: u8) {
        if address < 0x8000 {
            self.keyframe();
            self.write_ram(address, value);
        }
    }

    /// The screen memory the ULA reads (main RAM).
    pub fn peek_screen(&self, address: u16) -> u8 {
        self.ram[(address & 0x7FFF) as usize]
    }

    /// Is the paged ROM selected one of the ULA's own (8-11)?
    #[inline(always)]
    fn internal_page(&self) -> bool {
        self.ula.rom_page() & 0x0C == 0x08
    }

    /// What the ULA's own pages read: the keyboard, or BASIC.
    #[inline(always)]
    fn read_internal_page(&self, address: u16) -> Option<u8> {
        if !self.internal_page() {
            None
        } else if self.ula.rom_page() & 2 != 0 {
            Some(self.basic[(address & 0x3FFF) as usize])
        } else {
            Some(self.read_keyboard(address))
        }
    }

    /// Address lines A0-A13 held low select keyboard columns.
    #[inline(always)]
    fn read_keyboard(&self, address: u16) -> u8 {
        let columns = self.key_columns.iter().enumerate();
        columns.fold(0, |data, (column, keys)| if address >> column & 1 == 0 { data | keys } else { data })
    }

    // MARK: Running

    /// Runs up to `count` 2MHz cycles, stopping early (on the exact cycle) if a watch fires. Returns the cycles run.
    pub fn run(&mut self, count: u64) -> u64 {
        // A debugger stop holds until it's resumed.
        if self.is_stopped_by_debugger() {
            return 0;
        }
        self.flush_keyframe();
        self.stop_requested = false;
        let mut done = 0;
        while done < count && !self.stop_requested {
            let into = self.cycles % REPLAY_CHUNK;
            if into == 0 {
                self.process_key_events();
                self.tick_rewinder();
            }
            done += self.run_chunk((count - done).min(REPLAY_CHUNK - into), true);
        }
        done
    }

    /// Runs for `seconds` of emulated time.
    pub fn run_seconds(&mut self, seconds: f64) {
        self.run((seconds * 2_000_000.0) as u64);
    }

    /// Runs `count` cycles, or (if `stoppable`) until a stop's requested. Returns the cycles run.
    pub(crate) fn run_chunk(&mut self, count: u64, stoppable: bool) -> u64 {
        let Some(tv) = self.tv.take() else {
            return self.run_cycles(count, stoppable, |_| {});
        };
        let done = {
            let mut tv = tv.lock().unwrap_or_else(|e| e.into_inner());
            self.run_cycles(count, stoppable, |unit| tv.update(unit, 0, false))
        };
        self.tv = Some(tv);
        done
    }

    #[inline(always)]
    fn run_cycles(&mut self, count: u64, stoppable: bool, mut show: impl FnMut(&VideoUnit)) -> u64 {
        for i in 0..count {
            self.step();
            show(&self.unit);
            if stoppable && self.stop_requested {
                return i + 1;
            }
        }
        count
    }

    /// Runs one 2MHz cycle.
    #[inline(always)]
    fn step(&mut self) {
        let trailing_edge = self.cycles & 1 != 0;

        // CPU.
        if self.stalled {
            // The clock comes back on a 1MHz boundary, unless the ULA still has the RAM.
            if trailing_edge && !(self.stall_for_ram && self.ula.contending()) {
                self.stalled = false;
            }
        } else if !self.break_held {
            self.cpu.tick();
            let address = self.cpu.abus;
            if address < 0x8000 {
                if !self.is_fast(address) {
                    self.stalled = true;
                    self.stall_for_ram = true;
                }
            } else if (0xFC00..0xFF00).contains(&address)
                // The keyboard.
                || address < 0xC000 && self.ula.rom_page() & 0x0E == 0x08
            {
                self.stalled = true;
                self.stall_for_ram = false;
            }
        }
        if !self.stalled && !self.break_held {
            self.access();
        }

        // Video.
        self.ula.tick_video(&self.ram, &mut self.unit);
        if self.ula.field_count() != self.last_field_count {
            self.last_field_count = self.ula.field_count();
            if self.idle.enabled {
                self.check_waiting();
            }
        }

        // Sound, at 250kHz.
        self.ula.tick_sound();
        if self.cycles & 7 == 0 {
            self.tick_audio();
        }

        // 1MHz: the cassette, and the expansions' clocks.
        if trailing_edge {
            self.tick_cassette();
            let (irq, nmi) = self.expansions.tick();
            self.cpu.set_irq(irq_device::EXPANSION, irq);
            self.cpu.set_nmi(nmi_device::EXPANSION, nmi);
        }
        self.cpu.set_irq(irq_device::ULA, self.ula.irq());

        self.cycles = self.cycles.wrapping_add(1);
    }

    #[inline(always)]
    fn tick_audio(&mut self) {
        if self.expansions.has_disk_controller() {
            self.hear_drives();
        }
        let Some(mixer) = &mut self.mixer else { return };
        let mut level = self.ula.sound_level() * 0.5;
        level += self.expansions.sound_level();
        if let Some(sounds) = &self.disc_drive_sounds {
            let [a, b] = &mut self.disc_noises;
            level += (a.next(sounds, self.disc_noise_step) + b.next(sounds, self.disc_noise_step)) * DISC_NOISE_GAIN;
        }
        if let Some(sample) = mixer.mix_level(level) {
            for ring in [&self.sample_ring, &self.recording_audio].into_iter().flatten() {
                ring.write(sample);
            }
        }
    }

    /// Passes what the drives have done to their noises.
    fn hear_drives(&mut self) {
        let sounds = self.disc_drive_sounds.as_deref();
        let noises = &mut self.disc_noises;
        self.expansions.drain_drive_events(|drive, event, has_disc| {
            if let (Some(sounds), Some(noise)) = (sounds, noises.get_mut(drive)) {
                noise.event(event, has_disc, sounds);
            }
        });
    }

    #[inline(always)]
    fn tick_cassette(&mut self) {
        let motor_on = self.ula.motor_on();
        if motor_on != self.last_motor {
            self.last_motor = motor_on;
            self.tell_host(HostEventKind::CassetteMotor(motor_on));
            if let Some(recorder) = &self.tape_recorder {
                lock(recorder).motor(motor_on, self.cycles);
            }
        }
        if !self.ula.transmitted.is_empty() {
            if let Some(recorder) = &self.tape_recorder {
                let mut recorder = lock(recorder);
                self.ula.transmitted.iter().for_each(|&byte| recorder.byte(byte, self.cycles));
            }
            self.ula.transmitted.clear();
        }
        if motor_on
            && let Some(tape) = &mut self.tape
            && tape.advance()
        {
            self.ula.tape_slot(tape.signal());
        }
    }

    /// Does the CPU's bus access.
    #[inline(always)]
    fn access(&mut self) {
        let address = self.cpu.abus;
        if self.cpu.access == BusAccess::Write {
            self.write(address, self.cpu.dbus);
            if self.debug_hooks {
                self.debug_accessed(address, BusAccess::Write);
            }
            return;
        }

        if self.cpu.access == BusAccess::Opcode {
            self.in_vdu_drivers = address & 0xE000 == 0xC000;
        }
        let page = self.ula.rom_page();
        match address {
            0..0x8000 => self.cpu.dbus = self.read_ram(address),
            0x8000..0xC000 => {
                if let Some(data) = self.read_internal_page(address) {
                    self.cpu.dbus = data;
                } else if let Some(data) = self.expansions.read(address, page) {
                    self.cpu.dbus = data;
                }
            }
            0xFC00..0xFE00 => {
                // (Nothing answering leaves the bus as it was.)
                if let Some(data) = self.expansions.read(address, page) {
                    self.cpu.dbus = data;
                }
            }
            0xFE00..0xFF00 => self.cpu.dbus = self.ula.read(address),
            _ => self.cpu.dbus = self.os[(address & 0x3FFF) as usize],
        }
        if self.debug_hooks {
            self.debug_accessed(address, self.cpu.access);
        }
        if self.opcode_hooks && self.cpu.access == BusAccess::Opcode {
            self.opcode_fetched();
        }
    }

    #[inline(always)]
    fn write(&mut self, address: u16, value: u8) {
        let page = self.ula.rom_page();
        match address {
            0..0x8000 => self.write_ram(address, value),
            0x8000..0xC000 => {
                if !self.internal_page() {
                    self.expansions.write(address, value, page);
                }
            }
            0xFC00..0xFE00 => {
                if address == 0xFC7F && self.configuration.memory.uses_master_ram_board() {
                    self.mrb_mapped = value & 0x80 == 0;
                }
                self.expansions.write(address, value, page);
                // The Plus 1's printer port, and First Byte's.
                if address == 0xFC71 {
                    self.tell_host(HostEventKind::Printed(value));
                }
            }
            0xFE00..0xFF00 => self.ula.write(address, value),
            _ => {}
        }
    }

    // MARK: Telling the host

    /// Whether to keep what's printed, and the cassette motor's changes, for `take_host_events`.
    pub fn set_listening(&mut self, on: bool) {
        self.listening = on;
        self.host_events.clear();
    }

    fn tell_host(&mut self, kind: HostEventKind) {
        if self.listening {
            self.host_events.push(HostEvent { cycle: self.cycles, kind });
        }
    }

    /// What's happened since this was last asked.
    pub fn take_host_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.host_events)
    }

    /// Battery-backed stores that have changed since this was last asked, with their contents, so they can be kept: the Plus 1
    /// slot's number for ACP's Advanced Battery-backed RAM, 2 more for a Click.
    pub fn take_battery_ram_changes(&mut self) -> Vec<(usize, Vec<u8>)> {
        let Some(plus1) = &mut self.expansions.plus1 else { return Vec::new() };
        let slots = plus1.slots.iter_mut().enumerate();
        let changes = slots.filter_map(|(slot, cartridge)| {
            let cartridge = cartridge.as_mut()?;
            let store = if matches!(cartridge, Cartridge::Click(_)) { slot + 2 } else { slot };
            Some((store, cartridge.take_changed_ram()?))
        });
        changes.collect()
    }

    // MARK: Peripherals

    /// Puts the card in an SD cartridge, if there is one: `make` is called for each.
    pub fn set_sd_card_storage(&mut self, make: impl Fn() -> Option<Box<dyn SDCardStorage>>) {
        for cartridge in self.expansions.plus1.iter_mut().flat_map(|plus1| plus1.slots.iter_mut()).flatten() {
            if let Cartridge::ElkSD(cartridge) = cartridge {
                cartridge.card.storage = make();
            }
        }
    }

    /// Holds a Click cartridge's button down, or lets it go.
    pub fn set_click_button(&mut self, down: bool) {
        for cartridge in self.expansions.plus1.iter_mut().flat_map(|plus1| plus1.slots.iter_mut()).flatten() {
            if let Cartridge::Click(click) = cartridge {
                click.button_down = down;
            }
        }
    }

    pub fn tape(&self) -> Option<&Tape> {
        self.tape.as_ref()
    }

    /// Puts a tape in (or takes it out), and gives back the one that was there.
    pub fn insert_tape(&mut self, tape: Option<Tape>) -> Option<Tape> {
        self.keyframe();
        std::mem::replace(&mut self.tape, tape)
    }

    pub fn rewind_tape(&mut self) {
        if let Some(tape) = &mut self.tape {
            tape.rewind();
        }
        self.keyframe();
    }

    /// Records what's saved to tape, until it's given None.
    pub fn set_tape_recorder(&mut self, recorder: Option<Arc<Mutex<TapeRecorder>>>) {
        self.ula.records_transmitted = recorder.is_some();
        if let Some(recorder) = &recorder {
            lock(recorder).motor(self.ula.motor_on(), self.cycles);
        }
        self.tape_recorder = recorder;
    }

    /// The disc controller: the Plus 3's, or a disc cartridge's (the first, if there are two).
    pub fn disk_controller(&self) -> Option<&WD1770> {
        self.expansions.disk_controller()
    }

    /// The disc drives, if there's a disc controller.
    pub fn drives(&self) -> &[DiscDrive] {
        self.disk_controller().map_or(&[], |fdc| &fdc.drives)
    }

    pub fn drive_mut(&mut self, drive: usize) -> Option<&mut DiscDrive> {
        self.expansions.disk_controller_mut()?.drives.get_mut(drive)
    }

    /// Puts a disc in a drive (or takes it out), and gives back the one that was there: or an error, with the disc, if there's
    /// no such drive.
    pub fn insert_disc(&mut self, disc: Option<Disc>, drive: usize) -> Result<Option<Disc>, Option<Disc>> {
        self.hear_drives();
        let Some(slot) = self.drive_mut(drive) else { return Err(disc) };
        let old = slot.insert(disc);
        self.keyframe();
        Ok(old)
    }

    /// Sets a joystick's position (x and y from -1, left or down, to 1, right or up) and fire button: the Plus 1's joystick 0
    /// or 1, and a digital interface's (joystick 0).
    pub fn set_joystick(&mut self, index: usize, x: f64, y: f64, fire: bool) {
        self.record(Input::Joystick { index, x, y, fire });
        self.apply_joystick(index, x, y, fire);
    }

    pub(crate) fn apply_joystick(&mut self, index: usize, x: f64, y: f64, fire: bool) {
        if let Some(plus1) = &mut self.expansions.plus1 {
            plus1.set_joystick(index, x, y, fire);
        }
        if index == 0
            && let Some(joystick) = &mut self.expansions.joystick
        {
            joystick.set_joystick(x, y, fire);
        }
    }

    pub fn lights(&self) -> Lights {
        Lights {
            caps_lock: self.ula.caps_lock_light(),
            cassette_motor: self.ula.motor_on(),
            disc: self.disk_controller().is_some_and(|fdc| (0..2).any(|drive| fdc.drive_light(drive))),
        }
    }

    // MARK: Audio

    pub fn attach_audio(&mut self, sample_rate: i32, ring: Arc<SampleRing>) {
        self.mixer = Some(SoundMixer::new(sample_rate));
        self.sample_ring = Some(ring);
    }

    pub fn detach_audio(&mut self) {
        self.mixer = None;
        self.sample_ring = None;
    }

    pub fn set_disc_drive_sounds(&mut self, sounds: Option<Arc<DiscDriveSounds>>) {
        self.hear_drives();
        self.disc_noises = Default::default();
        self.disc_noise_step = sounds.as_ref().map_or(0.0, |sounds| sounds.rate()) / SoundMixer::CHIP_RATE as f64;
        self.disc_drive_sounds = sounds;
    }
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// An image as a 16K ROM (an empty socket reads &FF).
fn rom_page(image: &[u8]) -> Box<[u8; 0x4000]> {
    let mut page = Box::new([0xFF; 0x4000]);
    let count = image.len().min(page.len());
    page[..count].copy_from_slice(&image[..count]);
    page
}

fn make_expansions(configuration: &Configuration, now: &DateParts) -> Expansions {
    let roms = &configuration.roms;
    let mut expansions = Expansions::default();
    if configuration.plus1
        && let Some(rom) = &roms.plus1
    {
        let mut plus1 = Box::new(Plus1::new(rom));
        for (slot, kind) in configuration.cartridges.iter().take(2).enumerate() {
            plus1.insert(kind.as_ref().and_then(|kind| make_cartridge(kind, roms, now)), slot);
        }
        expansions.plus1 = Some(plus1);
    }
    if let Some(filing_system) = configuration.plus3 {
        let mut paged_roms = Vec::new();
        paged_roms.extend(roms.adfs.as_ref().map(|adfs| PagedROM::new(4, adfs, false)));
        if filing_system == DiscFilingSystem::ADFSAndDFS {
            paged_roms.extend(roms.dfs.as_ref().map(|dfs| PagedROM::new(3, dfs, true)));
        }
        expansions.plus3 = Some(Box::new(Plus3::new(paged_roms)));
    }
    if configuration.joystick_interface == Some(JoystickInterface::FirstByte) {
        expansions.joystick = Some(FirstByteJoystick::default());
    }
    if configuration.printer_interface == Some(PrinterInterface::FirstByte) {
        expansions.printer = Some(FirstBytePrinter);
    }
    if !configuration.rom_box.is_empty() {
        expansions.rom_box = Some(Box::new(ROMBox::new(&configuration.rom_box)));
    }
    expansions
}

fn make_cartridge(kind: &CartridgeKind, roms: &ROMSet, now: &DateParts) -> Option<Cartridge> {
    Some(match kind {
        CartridgeKind::ROM { name, lower: Some(image), upper: None } => {
            Cartridge::ROM(ROMCartridge::single(name, image))
        }
        CartridgeKind::ROM { name, lower, upper } => {
            Cartridge::ROM(ROMCartridge::pair(name, lower.as_deref(), upper.as_deref()))
        }
        CartridgeKind::SoundExpansion {} => {
            Cartridge::SoundExpansion(SoundExpansion::new(roms.sound_expansion.as_ref()?))
        }
        CartridgeKind::BatteryBackedRAM { contents } => {
            Cartridge::BatteryBackedRAM(BatteryBackedRAMCartridge::new(contents.as_deref()))
        }
        CartridgeKind::QuarterMegRAM {} => Cartridge::QuarterMegRAM(QuarterMegRAMCartridge::default()),
        CartridgeKind::Tube { host_rom } => {
            Cartridge::Tube(Box::new(TubeCartridge::new(host_rom.as_deref(), roms.tube_client.as_ref()?)))
        }
        CartridgeKind::Disc { model, rom } => Cartridge::Disc(Box::new(DiscCartridge::new(*model, rom))),
        CartridgeKind::MegaGames { image } => Cartridge::MegaGames(MegaGamesCartridge::new(image)),
        CartridgeKind::StopPress64 { rom } => Cartridge::StopPress64(StopPress64Cartridge::new(rom)),
        CartridgeKind::Click { rom, ram } => Cartridge::Click(Box::new(ClickCartridge::new(rom, ram.as_deref(), now))),
        CartridgeKind::ElkSD { rom } => Cartridge::ElkSD(Box::new(ElkSDCartridge::new(rom, None))),
    })
}
