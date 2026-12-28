//! The machine: running it, its keyboard and joysticks, memory, and what it tells its host.

use std::ffi::c_void;

use elk_core::cpu::M6502;
use elk_core::devices::{DateParts, SDCardStorage};
use elk_core::expansions::rom_box::Socket;
use elk_core::machine::electron::HostEventKind;
use elk_core::machine::input::TapeLoad;
use elk_core::machine::{Electron, ElkKey};

use crate::support::{Bytes, from_plist, from_raw, into_raw, slice, text};
use crate::wire::WireConfiguration;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Date {
    year: i64,
    month: i64,
    day: i64,
    weekday: i64,
    hour: i64,
    minute: i64,
    second: i64,
}

impl From<Date> for DateParts {
    fn from(d: Date) -> Self {
        DateParts {
            year: d.year,
            month: d.month,
            day: d.day,
            weekday: d.weekday,
            hour: d.hour,
            minute: d.minute,
            second: d.second,
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_new(
    configuration: *const u8,
    length: usize,
    now: Date,
    error: *mut Bytes,
) -> *mut Electron {
    let wire: Result<WireConfiguration, _> = unsafe { from_plist(configuration, length) };
    let configuration = wire
        .map_err(|e| e.to_string())
        .and_then(|wire| wire.configuration().ok_or_else(|| "there's an unknown cartridge".to_owned()));
    match configuration {
        Ok(configuration) => into_raw(Electron::new(configuration, &now.into())),
        Err(e) => {
            unsafe { Bytes::report(error, e) };
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_free(m: *mut Electron) {
    drop(unsafe { from_raw(m) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_configuration(m: &Electron) -> Bytes {
    Bytes::plist(&WireConfiguration::from(m.configuration()))
}

/// A ROM as a ROMBox's socket holds it: 16K.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_rom_box_image(bytes: *const u8, length: usize) -> Bytes {
    Socket::rom_image(unsafe { slice(bytes, length) }).into()
}

// MARK: Running

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_run(m: &mut Electron, cycles: u64) -> u64 {
    m.run(cycles)
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_cycles(m: &Electron) -> u64 {
    m.cycles()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_power_on(m: &mut Electron) {
    m.power_on();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_reset(m: &mut Electron) {
    m.reset();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_run_until_idle(m: &mut Electron, max_seconds: f64) -> bool {
    m.run_until_idle(max_seconds)
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_run_until_address(m: &mut Electron, address: u16, max_seconds: f64) -> bool {
    m.run_until_address(address, max_seconds)
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_watch_for_idle(m: &mut Electron, enabled: bool) {
    m.watch_for_idle(enabled);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_reached_idle(m: &Electron) -> bool {
    m.reached_idle()
}

/// Watches for the CPU reaching `address`; stops watching if it's not an address (-1).
#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_watch(m: &mut Electron, address: i32) {
    m.watch(u16::try_from(address).ok());
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_reached_watch_address(m: &Electron) -> bool {
    m.reached_watch_address()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_load_new(m: &Electron) -> *mut TapeLoad {
    into_raw(TapeLoad::new(m))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_load_step() -> f64 {
    TapeLoad::STEP
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_load_check(load: &mut TapeLoad, m: &Electron) -> bool {
    load.check(m)
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_tape_load_started(load: &TapeLoad) -> bool {
    load.started
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_tape_load_free(load: *mut TapeLoad) {
    let _ = unsafe { from_raw(load) };
}

// MARK: Memory

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_peek(m: &Electron, address: u16) -> u8 {
    m.peek(address)
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_poke(m: &mut Electron, address: u16, value: u8) {
    m.poke(address, value);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_peek_screen(m: &Electron, address: u16) -> u8 {
    m.peek_screen(address)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_load(m: &mut Electron, bytes: *const u8, length: usize, address: u16) {
    m.load(unsafe { slice(bytes, length) }, address);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_load_basic(m: &mut Electron, program: *const u8, length: usize) {
    m.load_basic(unsafe { slice(program, length) });
}

// MARK: Input

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_set_key(m: &mut Electron, key: u8, down: bool) {
    m.set_key(ElkKey(key), down);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_is_key_down(m: &Electron, key: u8) -> bool {
    m.is_key_down(ElkKey(key))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_release_all_keys(m: &mut Electron) {
    m.release_all_keys();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_type(m: &mut Electron, characters: *const u8, length: usize) {
    m.type_text(&unsafe { text(characters, length) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_is_typing(m: &Electron) -> bool {
    m.is_typing()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_paste(m: &mut Electron, characters: *const u8, length: usize) {
    m.paste(&unsafe { text(characters, length) });
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_is_pasting(m: &Electron) -> bool {
    m.is_pasting()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_press_break(m: &mut Electron) {
    m.press_break();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_break_holding(m: &mut Electron, key: u8) {
    m.break_holding(ElkKey(key));
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_set_joystick(m: &mut Electron, index: i32, x: f64, y: f64, fire: bool) {
    if let Ok(index) = usize::try_from(index) {
        m.set_joystick(index, x, y, fire);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_set_click_button(m: &mut Electron, down: bool) {
    m.set_click_button(down);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_input_description(m: &Electron) -> Bytes {
    m.input_description().into()
}

#[repr(C)]
pub struct Typing {
    key: u8,
    shift: bool,
    ctrl: bool,
}

/// How a character (its Unicode scalar) is typed; false if it can't be.
#[unsafe(no_mangle)]
pub extern "C" fn elk_key_for_character(character: u32, typing: &mut Typing) -> bool {
    let Some(t) = char::from_u32(character).and_then(ElkKey::for_character) else { return false };
    *typing = Typing { key: t.key.0, shift: t.shift, ctrl: t.ctrl };
    true
}

/// A key by name, or -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_key_named(name: *const u8, length: usize) -> i32 {
    ElkKey::named(&unsafe { text(name, length) }).map_or(-1, |key| key.0 as i32)
}

// MARK: What it shows and prints

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_screen_text(m: &Electron) -> Bytes {
    m.screen_text().join("\n").into()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_set_capture_output(m: &mut Electron, on: bool) {
    m.set_capture_output(on);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_captured_output(m: &Electron) -> Bytes {
    m.captured_output().to_vec().into()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_machine_set_captured_output(m: &mut Electron, bytes: *const u8, length: usize) {
    m.set_captured_output(unsafe { slice(bytes, length) });
}

#[repr(C)]
pub struct Lights {
    caps_lock: bool,
    cassette_motor: bool,
    disc: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_lights(m: &Electron) -> Lights {
    let lights = m.lights();
    Lights { caps_lock: lights.caps_lock, cassette_motor: lights.cassette_motor, disc: lights.disc }
}

#[repr(C)]
pub struct Ula {
    screen_mode: u8,
    rom_page: u8,
    counter: u8,
    comms_mode: u8,
    motor_on: bool,
    caps_lock_light: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_ula(m: &Electron) -> Ula {
    Ula {
        screen_mode: m.ula.screen_mode(),
        rom_page: m.ula.rom_page(),
        counter: m.ula.counter(),
        comms_mode: m.ula.comms_mode() as u8,
        motor_on: m.ula.motor_on(),
        caps_lock_light: m.ula.caps_lock_light(),
    }
}

#[repr(C)]
pub struct Cpu {
    pc: u16,
    abus: u16,
    a: u8,
    x: u8,
    y: u8,
    s: u8,
    p: u8,
    about_to_execute: bool,
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_cpu(m: &Electron) -> Cpu {
    let cpu: &M6502 = &m.cpu;
    Cpu {
        pc: cpu.pc,
        abus: cpu.abus,
        a: cpu.a,
        x: cpu.x,
        y: cpu.y,
        s: cpu.s,
        p: cpu.p(),
        about_to_execute: cpu.is_about_to_execute(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_halt_cpu(m: &mut Electron) {
    m.cpu.halt();
}

// MARK: What it tells its host

#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_set_listening(m: &mut Electron, on: bool) {
    m.set_listening(on);
}

/// Tells `event` of what's been printed (0, and the byte) and the cassette motor's changes (1, and 0 or 1) since last asked,
/// each with the cycle it happened at.
#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_take_events(
    m: &mut Electron,
    context: *mut c_void,
    event: extern "C" fn(*mut c_void, u64, u8, u8),
) {
    for e in m.take_host_events() {
        match e.kind {
            HostEventKind::Printed(byte) => event(context, e.cycle, 0, byte),
            HostEventKind::CassetteMotor(on) => event(context, e.cycle, 1, on as u8),
        }
    }
}

/// Tells `changed` (if it isn't null) of each battery-backed store that's changed since last asked: its number and contents.
#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_take_battery_ram(
    m: &mut Electron,
    context: *mut c_void,
    changed: Option<extern "C" fn(*mut c_void, i32, *const u8, usize)>,
) {
    for (store, bytes) in m.take_battery_ram_changes() {
        if let Some(changed) = changed {
            changed(context, store as i32, bytes.as_ptr(), bytes.len());
        }
    }
}

/// An SD card's blocks, which the host keeps.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SDCardCallbacks {
    context: *mut c_void,
    block_count: extern "C" fn(*mut c_void) -> usize,
    read: extern "C" fn(*mut c_void, usize, *mut u8),
    write: extern "C" fn(*mut c_void, usize, *const u8),
}

struct HostSDCard(SDCardCallbacks);

// The machine's only used by one thread at a time, and the card with it.
unsafe impl Send for HostSDCard {}

impl SDCardStorage for HostSDCard {
    fn block_count(&self) -> usize {
        (self.0.block_count)(self.0.context)
    }

    fn read_block(&mut self, index: usize) -> [u8; 512] {
        let mut block = [0; 512];
        (self.0.read)(self.0.context, index, block.as_mut_ptr());
        block
    }

    fn write_block(&mut self, index: usize, block: &[u8; 512]) {
        (self.0.write)(self.0.context, index, block.as_ptr());
    }
}

/// Puts a card in an SD cartridge, or with null takes it out. The host keeps `context` alive while it's in.
#[unsafe(no_mangle)]
pub extern "C" fn elk_machine_set_sd_card(m: &mut Electron, card: Option<&SDCardCallbacks>) {
    m.set_sd_card_storage(|| card.map(|card| Box::new(HostSDCard(*card)) as Box<dyn SDCardStorage>));
}
