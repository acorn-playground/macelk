//! Typing, pasting, and watching for the machine to wait for input.
//!
//! After MacBeeb's BBCMicro+Input.swift.

use serde::{Deserialize, Serialize};

use super::electron::{Electron, REPLAY_CHUNK};
use super::elk_key::ElkKey;
use crate::state::rewinder::Input;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KeyEvent {
    pub cycle: u64,
    pub key: ElkKey,
    pub down: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Paste {
    pub text: Vec<u8>,
    pub index: usize,
    /// Waiting for OSRDCH to be called: a key is held to wake it.
    pub waiting: bool,
}

/// How long typed keys are held, and the gap after release. The OS scans the keyboard every 10ms, so this is comfortably
/// long.
const TYPING_KEY_DOWN_CYCLES: u64 = 2_000_000 * 40 / 1000;
const TYPING_KEY_UP_CYCLES: u64 = 2_000_000 * 40 / 1000;

/// OS entry point.
const OSRDCH: u16 = 0xFFE0;

/// How long the machine must be waiting for input to count as idle: half a second.
const WAITING_CYCLES: u64 = 1_000_000;
/// The longest gap between keyboard polls that's still polling.
const KEYBOARD_POLL_GAP: u64 = 200_000;

/// Watching for the machine to wait for input (see `Electron::watch_for_idle`).
#[derive(Default)]
pub(crate) struct IdleWatch {
    pub enabled: bool,
    pub reached: bool,
    last_activity: u64,
    polling_since: u64,
    last_keyboard_poll: u64,
    last_screen_hash: u64,
    /// The screen before it last changed: the OS flashes the cursor by writing it into screen memory, so toggling between two
    /// pictures isn't activity.
    previous_screen_hash: u64,
}

impl Electron {
    pub fn is_key_down(&self, key: ElkKey) -> bool {
        if key == ElkKey::BREAK {
            return self.break_held;
        }
        key.is_in_matrix() && self.key_columns[key.column()] & 1 << key.bit() != 0
    }

    /// Presses or releases a key now.
    pub fn set_key(&mut self, key: ElkKey, down: bool) {
        self.record(Input::Key { key, down });
        self.apply_key(key, down);
    }

    pub(crate) fn apply_key(&mut self, key: ElkKey, down: bool) {
        if key == ElkKey::BREAK {
            // The CPU is held in reset while BREAK is down, and starts when it's released.
            if self.break_held && !down {
                self.reset();
            }
            self.break_held = down;
            return;
        }
        if !key.is_in_matrix() {
            return;
        }
        if down {
            self.key_columns[key.column()] |= 1 << key.bit();
        } else {
            self.key_columns[key.column()] &= !(1 << key.bit());
        }
    }

    /// Types `text` through the keyboard matrix, one key at a time, starting after anything already being typed. Characters
    /// that can't be typed are skipped. "\n" and "\r" press RETURN.
    pub fn type_text(&mut self, text: &str) {
        self.keyframe();
        let mut time = self.cycles;
        if let Some(last) = self.key_events.back() {
            time = time.max(last.cycle + TYPING_KEY_UP_CYCLES);
        }
        // With caps lock on (as the Electron starts), SHIFT gives lower case.
        let caps_lock = self.ula.caps_lock_light();
        let mut characters = text.chars().peekable();
        while let Some(character) = characters.next() {
            // "\r\n" is one RETURN, and a letter with an accent of its own can't be typed.
            if character == '\r' && characters.peek() == Some(&'\n') {
                continue;
            }
            if characters.next_if(|&next| is_combining(next)).is_some() {
                while characters.next_if(|&next| is_combining(next)).is_some() {}
                continue;
            }
            let Some(mut typing) = ElkKey::for_character(character) else { continue };
            if caps_lock && character.is_ascii_alphabetic() {
                typing.shift = !typing.shift;
            }
            let modifier = if typing.shift {
                Some(ElkKey::SHIFT)
            } else if typing.ctrl {
                Some(ElkKey::CTRL)
            } else {
                None
            };
            let mut event = |key, down, cycle| self.key_events.push_back(KeyEvent { cycle, key, down });
            if let Some(modifier) = modifier {
                event(modifier, true, time);
            }
            event(typing.key, true, time);
            time += TYPING_KEY_DOWN_CYCLES;
            event(typing.key, false, time);
            if let Some(modifier) = modifier {
                event(modifier, false, time);
            }
            time += TYPING_KEY_UP_CYCLES;
        }
    }

    /// Presses and releases BREAK.
    pub fn press_break(&mut self) {
        self.keyframe();
        self.apply_key(ElkKey::BREAK, true);
        self.schedule(200_000, ElkKey::BREAK);
    }

    /// BREAK with a key held (released a second later): SHIFT boots the disc or cartridge, CTRL resets as at power on, and
    /// filing systems take letters (A for ADFS, D for DFS, T for the tape).
    pub fn break_holding(&mut self, key: ElkKey) {
        self.keyframe();
        self.apply_key(key, true);
        self.apply_key(ElkKey::BREAK, true);
        self.schedule(200_000, ElkKey::BREAK);
        self.schedule(2_000_000, key);
    }

    /// Releases `key` in `delay` cycles.
    fn schedule(&mut self, delay: u64, key: ElkKey) {
        let event = KeyEvent { cycle: self.cycles + delay, key, down: false };
        let index = self.key_events.iter().position(|e| e.cycle > event.cycle).unwrap_or(self.key_events.len());
        self.key_events.insert(index, event);
    }

    /// True while typed text is still being entered.
    pub fn is_typing(&self) -> bool {
        !self.key_events.is_empty()
    }

    /// Applies key events that are due.
    pub(crate) fn process_key_events(&mut self) {
        while let Some(event) = self.key_events.pop_front_if(|event| event.cycle <= self.cycles) {
            self.apply_key(event.key, event.down);
        }
    }

    /// Releases every key (e.g. when the window loses focus).
    pub fn release_all_keys(&mut self) {
        self.record(Input::ReleaseAllKeys);
        self.apply_release_all_keys();
    }

    pub(crate) fn apply_release_all_keys(&mut self) {
        self.key_columns = [0; 14];
        if self.break_held {
            self.apply_key(ElkKey::BREAK, false);
        }
    }

    // MARK: Paste

    /// Enters text as if typed, but fast: each call to OSRDCH returns the next character. (b2's method, as MacBeeb does it: a
    /// key is pressed to wake the OS, then erased with DELETE.) "\n" is RETURN.
    pub fn paste(&mut self, text: &str) {
        let bytes: Vec<u8> =
            text.chars().filter(char::is_ascii).map(|c| if c == '\n' { b'\r' } else { c as u8 }).collect();
        if bytes.is_empty() {
            return;
        }
        self.keyframe();
        self.paste = Some(Paste { text: bytes, index: 0, waiting: true });
        self.apply_key(ElkKey::SPACE, true);
        self.update_opcode_hooks();
    }

    pub fn is_pasting(&self) -> bool {
        self.paste.is_some()
    }

    pub(crate) fn update_opcode_hooks(&mut self) {
        self.opcode_hooks =
            self.paste.is_some() || self.idle.enabled || self.capture_output || self.watch_address.is_some();
    }

    /// The vector at `address` (in page 2).
    fn vector(&self, address: u16) -> u16 {
        u16::from_le_bytes([self.peek(address), self.peek(address + 1)])
    }

    /// Called at each opcode fetch while `opcode_hooks` is set, with the opcode on the data bus.
    pub(crate) fn opcode_fetched(&mut self) {
        let address = self.cpu.abus;
        if self.watch_address == Some(address) {
            self.reached_watch_address = true;
            self.stop_requested = true;
        }
        if self.idle.enabled {
            // Looking in the keyboard buffer (REMV and CNPV, buffer 0).
            if self.cpu.x == 0 && (address == self.vector(0x22C) || address == self.vector(0x22E)) {
                self.idle.keyboard_polled(self.cycles);
            }
        }
        // Capture at WRCHV's target: OSASCI and OSNEWL jump there directly.
        if self.capture_output && address == self.vector(0x20E) {
            self.captured_output.push(self.cpu.a);
        }
        if address == OSRDCH
            && let Some(mut paste) = self.paste.take()
        {
            if paste.waiting {
                self.apply_key(ElkKey::SPACE, false);
                paste.waiting = false;
                self.cpu.a = 127;
            } else {
                self.cpu.a = paste.text[paste.index];
                paste.index += 1;
            }
            self.paste = (paste.index < paste.text.len()).then_some(paste);
            // No Escape, and pretend the instruction was RTS.
            self.cpu.c = false;
            self.cpu.dbus = 0x60;
            self.update_opcode_hooks();
        }
    }

    // MARK: Captured output

    /// Starts or stops keeping the characters written through WRCHV.
    pub fn set_capture_output(&mut self, on: bool) {
        self.capture_output = on;
        self.update_opcode_hooks();
    }

    /// The characters written while capturing.
    pub fn captured_output(&self) -> &[u8] {
        &self.captured_output
    }

    pub fn set_captured_output(&mut self, bytes: &[u8]) {
        self.captured_output = bytes.to_vec();
    }

    // MARK: Idle

    /// Watches for the machine waiting for input, with nothing left to type or paste: when it happens `reached_idle` is set
    /// and `run` stops.
    ///
    /// Waiting is seen by what the machine does: polling the OS's keyboard buffer (not the matrix, which the OS scans from its
    /// interrupt whatever is running) with nothing else happening (the picture unchanged, no cassette or disc motor running)
    /// for half a second.
    pub fn watch_for_idle(&mut self, enabled: bool) {
        self.idle = IdleWatch {
            enabled,
            last_activity: self.cycles,
            polling_since: self.cycles,
            last_keyboard_poll: self.cycles.wrapping_sub(KEYBOARD_POLL_GAP + 1),
            ..Default::default()
        };
        self.update_opcode_hooks();
    }

    pub fn reached_idle(&self) -> bool {
        self.idle.reached
    }

    /// The screen's contents, hashed (to see whether anything's changing).
    fn hash_screen(&self) -> u64 {
        self.ram[0x3000..]
            .iter()
            .fold(0xCBF2_9CE4_8422_2325, |hash: u64, &byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01B3))
    }

    /// At each field while watching for idle: is the machine still waiting?
    pub(crate) fn check_waiting(&mut self) {
        let hash = self.hash_screen();
        let busy = self.paste.is_some()
            || !self.key_events.is_empty()
            || self.ula.motor_on()
            || self.expansions.disk_controller().is_some_and(|fdc| fdc.drives.iter().any(|drive| drive.spinning()));
        if self.idle.check(hash, busy, self.cycles) {
            self.idle.reached = true;
            self.stop_requested = true;
        }
    }

    /// Watches for the CPU reaching `address` (None stops watching).
    pub fn watch(&mut self, address: Option<u16>) {
        self.watch_address = address;
        self.reached_watch_address = false;
        self.update_opcode_hooks();
    }

    pub fn reached_watch_address(&self) -> bool {
        self.reached_watch_address
    }

    /// Runs until the machine is waiting for a key, with nothing left to type or paste, then a little longer. Returns false if
    /// that didn't happen within `max_seconds`.
    pub fn run_until_idle(&mut self, max_seconds: f64) -> bool {
        self.watch_for_idle(true);
        self.run_until(max_seconds, |machine| machine.idle.reached);
        let reached = self.idle.reached;
        self.watch_for_idle(false);
        if reached {
            self.run_seconds(0.01);
        }
        reached
    }

    /// Runs until the CPU is about to execute the instruction at `address`.
    pub fn run_until_address(&mut self, address: u16, max_seconds: f64) -> bool {
        self.watch(Some(address));
        self.run_until(max_seconds, |machine| machine.reached_watch_address);
        let reached = self.reached_watch_address;
        self.watch(None);
        reached
    }

    /// Runs until `done`, `max_seconds` has gone, or the debugger stops the machine.
    fn run_until(&mut self, max_seconds: f64, done: impl Fn(&Self) -> bool) {
        let deadline = self.cycles + (max_seconds * 2_000_000.0) as u64;
        while !done(self) && self.cycles < deadline && !self.is_stopped_by_debugger() {
            self.run((deadline - self.cycles).min(200_000));
        }
    }

    // MARK: Loading programs

    /// Copies `bytes` into RAM at `address`.
    pub fn load(&mut self, bytes: &[u8], address: u16) {
        for (offset, &byte) in bytes.iter().enumerate() {
            self.poke(address.wrapping_add(offset as u16), byte);
        }
    }

    /// Installs a tokenised BASIC program at PAGE, as LOAD would.
    pub fn load_basic(&mut self, program: &[u8]) {
        let page = (self.peek(0x18) as u16) << 8;
        self.load(program, page);
        let [low, high] = page.wrapping_add(program.len() as u16).to_le_bytes();
        // TOP and the start of variables (LOMEM/VARTOP).
        for address in [0x02, 0x12] {
            self.poke(address, low);
            self.poke(address + 1, high);
        }
    }

    /// The keyboard's state, for diagnostics: BREAK, the keys held and the scheduled key events.
    pub fn input_description(&self) -> String {
        let columns = self.key_columns.iter().enumerate().filter(|(_, keys)| **keys != 0);
        let held: Vec<String> = columns.map(|(column, keys)| format!("{column}:{keys:b}")).collect();
        format!("break {} held [{}] events {}", self.break_held, held.join(" "), self.key_events.len())
    }

    /// Runs exactly `count` cycles, ignoring debugger stops and watches.
    pub(crate) fn replay(&mut self, count: u64) {
        let mut remaining = count;
        while remaining > 0 {
            if self.cycles.is_multiple_of(REPLAY_CHUNK) {
                self.process_key_events();
            }
            let chunk = remaining.min(REPLAY_CHUNK - self.cycles % REPLAY_CHUNK);
            self.run_chunk(chunk, false);
            remaining -= chunk;
        }
    }
}

/// The accents that join the letter before them, and what chooses its form.
fn is_combining(character: char) -> bool {
    matches!(character, '\u{300}'..='\u{36F}' | '\u{20D0}'..='\u{20FF}' | '\u{FE00}'..='\u{FE0F}' | '\u{200D}')
}

impl IdleWatch {
    fn keyboard_polled(&mut self, now: u64) {
        if now.wrapping_sub(self.last_keyboard_poll) > KEYBOARD_POLL_GAP {
            self.polling_since = now;
        }
        self.last_keyboard_poll = now;
    }

    /// Given the screen's hash and whether anything else is going on: has the machine been waiting long enough?
    fn check(&mut self, hash: u64, busy: bool, now: u64) -> bool {
        let screen_changed = hash != self.last_screen_hash && hash != self.previous_screen_hash;
        if hash != self.last_screen_hash {
            self.previous_screen_hash = self.last_screen_hash;
            self.last_screen_hash = hash;
        }
        if screen_changed || busy {
            self.last_activity = now;
        }
        now.wrapping_sub(self.last_keyboard_poll) <= KEYBOARD_POLL_GAP
            && now.wrapping_sub(self.last_activity) >= WAITING_CYCLES
            && now.wrapping_sub(self.polling_since) >= WAITING_CYCLES
    }
}

/// Watches for a tape to have been loaded: until, once the motor's started, either it's been off for 20 seconds (loaders
/// pause for less between files) or nothing's been read from the tape for 10 (a loader that waits for a key with the motor
/// on), or the tape's run out. The caller runs the machine for `STEP` seconds between checks (a session may have its own way
/// of doing it).
pub struct TapeLoad {
    off: f64,
    quiet: f64,
    pub started: bool,
    read: bool,
    bytes: i64,
}

impl TapeLoad {
    pub const STEP: f64 = 0.1;

    pub fn new(machine: &Electron) -> Self {
        TapeLoad { off: 0.0, quiet: 0.0, started: false, read: false, bytes: machine.ula.tape_bytes_read() }
    }

    /// After each step: whether it's finished.
    pub fn check(&mut self, machine: &Electron) -> bool {
        let motor_on = machine.ula.motor_on();
        if motor_on {
            self.started = true;
            self.off = 0.0;
        } else {
            self.off += Self::STEP;
        }
        // (Quiet only counts with the motor on: between files a loader may stop it to get on with something. Nor before the
        // first byte: a tape may start with a long leader.)
        let bytes = machine.ula.tape_bytes_read();
        if bytes != self.bytes || !motor_on || !self.read {
            self.read |= bytes != self.bytes;
            self.bytes = bytes;
            self.quiet = 0.0;
        } else {
            self.quiet += Self::STEP;
        }
        // (Or the tape's run out: nothing more's coming.)
        self.started && (self.off >= 20.0 || self.quiet >= 10.0 || machine.tape().is_none_or(|tape| tape.is_at_end()))
    }
}
