//! The ElkWasm ABI: flat C functions over opaque machine handles, exported from the WebAssembly module (and callable natively,
//! so the tests below run the very same code). web/src/elk-wasm.ts wraps it for JavaScript. After MacBeeb's, with the same
//! conventions:
//!
//! - Functions that can fail return an i32: 0 (or a non-negative result) for success, or a negative `Status`, with a message
//!   from elk_error_ptr/elk_error_len.
//! - Bytes passed in are copied before the call returns; the caller frees its buffer (elk_alloc/elk_free give it one in linear
//!   memory).
//! - Bytes passed out go in the result buffer: the call returns their length and elk_result_ptr says where they are, until the
//!   next call that produces a result.
//! - elk_video_frame's pointer stays valid until the machine is released.
//! - Nothing traps on bad input: handles, lengths, kinds and formats are checked.
//!
//! Nothing here emulates anything: it's bookkeeping between the flat ABI and the machine. The host supplies the ROMs.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use elk_core::audio::SampleRing;
use elk_core::devices::mc146818::DateParts;
use elk_core::discs::disc::{Disc, DiscError, ImageFormat};
use elk_core::machine::configuration::{Configuration, DiscFilingSystem, MemoryUpgrade, ROMSet};
use elk_core::machine::{Electron, ElkKey};
use elk_core::state::SaveStateFile;
use elk_core::state::electron_state::RestoreError;
use elk_core::state::save_state_file::FileError;
use elk_core::tape::csw::{self, CSWError};
use elk_core::tape::uef::{self, UEFError};
use elk_core::video::TVOutput;

#[derive(Clone, Copy, Debug)]
#[repr(i32)]
enum Status {
    InvalidHandle = -1,
    InvalidArgument = -2,
    /// The machine hasn't been powered on (it needs its OS and BASIC first).
    NotReady = -3,
    /// A ROM, tape, disc image or save state that isn't one.
    BadData = -4,
    Unsupported = -5,
    LimitReached = -6,
}

/// The ABI's version: changes when a function changes meaning.
const ABI_VERSION: i32 = 1;

mod limits {
    pub const MACHINES: usize = 8;
    pub const ROM_BYTES: usize = 0x4000;
    pub const TAPE_BYTES: usize = 8 << 20;
    pub const DISC_BYTES: usize = 1 << 20;
    pub const STATE_BYTES: usize = 32 << 20;
    pub const TEXT_BYTES: usize = 64 << 10;
    /// 10 seconds of the Electron's time per call.
    pub const RUN_CYCLES: i32 = 20_000_000;
}

const DISC_FORMATS: [(ImageFormat, &str); 4] =
    [(ImageFormat::Ssd, "ssd"), (ImageFormat::Dsd, "dsd"), (ImageFormat::Adf, "adf"), (ImageFormat::Adl, "adl")];

#[derive(Clone, Copy, Default)]
struct Joystick {
    x: f64,
    y: f64,
    fire: bool,
}

struct WasmMachine {
    configuration: Configuration,
    machine: Option<Electron>,
    tv: Arc<Mutex<TVOutput>>,
    /// Sound, when the host's asked for it: the samples the machine makes, at the host's rate, waiting for it to take them.
    audio: Option<(i32, Arc<SampleRing>)>,
    /// The joysticks as the host last set them (they stay plugged in through a power cycle).
    joysticks: [Joystick; 2],
    /// The last frame as RGBA8, converted when it's asked for.
    rgba: Box<[u32]>,
    rgba_frame: Option<u64>,
}

impl WasmMachine {
    fn new() -> Self {
        let roms = ROMSet {
            os: Vec::new().into(),
            basic: Vec::new().into(),
            plus1: None,
            adfs: None,
            dfs: None,
            mrb_os: None,
            sound_expansion: None,
            tube_client: None,
        };
        WasmMachine {
            configuration: Configuration::new(roms),
            machine: None,
            tv: Arc::default(),
            audio: None,
            joysticks: Default::default(),
            rgba: vec![0xFF00_0000; TVOutput::WIDTH * TVOutput::HEIGHT].into(),
            rgba_frame: None,
        }
    }

    /// Builds the machine afresh from the configuration (a power cycle), keeping the tape and the discs (as the app does).
    fn power_on(&mut self) {
        let mut new = Electron::new(self.configuration.clone(), &now());
        if let Some(old) = &mut self.machine {
            for drive in 0..old.drives().len().min(new.drives().len()) {
                if let Ok(disc) = old.insert_disc(None, drive) {
                    let _ = new.insert_disc(disc, drive);
                }
            }
            new.insert_tape(old.insert_tape(None));
        }
        self.install(new);
    }

    /// Replaces the machine with one restored from a save state.
    fn restore(&mut self, file: SaveStateFile) -> Result<(), RestoreError> {
        let new = file.make_machine(&now())?;
        self.configuration = file.configuration;
        self.install(new);
        Ok(())
    }

    fn install(&mut self, mut new: Electron) {
        new.tv = Some(self.tv.clone());
        if let Some((rate, ring)) = &self.audio {
            new.attach_audio(*rate, ring.clone());
        }
        for (index, stick) in self.joysticks.iter().enumerate() {
            new.set_joystick(index, stick.x, stick.y, stick.fire);
        }
        self.machine = Some(new);
    }

    /// Starts (or, with None, stops) making sound at `rate` samples a second.
    fn set_audio(&mut self, rate: Option<i32>) {
        // Two seconds' worth: the host takes them far more often.
        self.audio = rate.map(|rate| (rate, Arc::new(SampleRing::new(rate as usize * 2))));
        if let Some(machine) = &mut self.machine {
            machine.detach_audio();
            if let Some((rate, ring)) = &self.audio {
                machine.attach_audio(*rate, ring.clone());
            }
        }
    }

    fn with_tv<T>(&self, body: impl FnOnce(&TVOutput) -> T) -> T {
        body(&self.tv.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The last complete frame, RGBA8 (bytes R, G, B, 255), top row first.
    fn frame_rgba(&mut self) -> *const u32 {
        let tv = self.tv.lock().unwrap_or_else(|e| e.into_inner());
        if self.rgba_frame != Some(tv.frame_count()) {
            self.rgba_frame = Some(tv.frame_count());
            for (to, &v) in self.rgba.iter_mut().zip(tv.last_frame()) {
                // 0x00RRGGBB to little-endian RGBA.
                *to = 0xFF00_0000 | (v & 0xFF) << 16 | (v & 0xFF00) | (v >> 16 & 0xFF);
            }
        }
        self.rgba.as_ptr()
    }

    /// FNV-1a over the last frame's pixels (0x00RRGGBB): the same frame gives the same hash on every host.
    fn frame_hash(&self) -> u32 {
        self.with_tv(|tv| {
            tv.last_frame()
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .fold(0x811C_9DC5, |hash: u32, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
        })
    }
}

/// Now (UTC: a module has no time zone), for a machine with a clock.
fn now() -> DateParts {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let days = seconds / 86_400;
    // Years from March, in 400-year eras (Howard Hinnant's civil_from_days).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    DateParts {
        year: yoe + era * 400 + i64::from(month <= 2),
        month,
        day: doy - (153 * mp + 2) / 5 + 1,
        weekday: (days + 4) % 7 + 1,
        hour: seconds / 3600 % 24,
        minute: seconds / 60 % 60,
        second: seconds % 60,
    }
}

#[derive(Default)]
struct Module {
    machines: BTreeMap<i32, WasmMachine>,
    next_handle: i32,
    /// The last error's message, and the last result, for the host to read.
    error: Vec<u8>,
    result: Vec<u8>,
}

thread_local! {
    // (A module has one thread. Natively, each has machines of its own.)
    static MODULE: RefCell<Module> = RefCell::default();
}

type Outcome = Result<i32, (Status, String)>;

fn fail<T>(status: Status, message: impl Into<String>) -> Result<T, (Status, String)> {
    Err((status, message.into()))
}

/// Runs an export's `body`, keeping any error's message.
fn call(body: impl FnOnce(&mut Module) -> Outcome) -> i32 {
    MODULE.with_borrow_mut(|module| {
        body(module).unwrap_or_else(|(status, message)| {
            module.error = message.into_bytes();
            status as i32
        })
    })
}

impl Module {
    fn machine(&mut self, handle: i32) -> Result<&mut WasmMachine, (Status, String)> {
        match self.machines.get_mut(&handle) {
            Some(m) => Ok(m),
            None => fail(Status::InvalidHandle, format!("no machine {handle}")),
        }
    }

    /// The powered-on machine, or the error.
    fn running(&mut self, handle: i32) -> Result<&mut Electron, (Status, String)> {
        match &mut self.machine(handle)?.machine {
            Some(machine) => Ok(machine),
            None => fail(Status::NotReady, format!("machine {handle} isn't powered on")),
        }
    }

    fn set_result(&mut self, bytes: Vec<u8>) -> Outcome {
        self.result = bytes;
        Ok(self.result.len() as i32)
    }
}

/// The `count` bytes the caller's passed, checking the pointer and size.
///
/// # Safety
/// `pointer` is null, or has `count` bytes.
unsafe fn bytes<'a>(pointer: *const u8, count: i32, limit: usize) -> Option<&'a [u8]> {
    let count = usize::try_from(count).ok().filter(|&count| count <= limit)?;
    match (count, pointer.is_null()) {
        (0, _) => Some(&[]),
        (_, true) => None,
        _ => Some(unsafe { std::slice::from_raw_parts(pointer, count) }),
    }
}

fn check_drive(drive: i32) -> Result<usize, (Status, String)> {
    if (0..=1).contains(&drive) {
        Ok(drive as usize)
    } else {
        fail(Status::InvalidArgument, format!("no drive {drive}"))
    }
}

fn disc_format(format: i32) -> Result<(ImageFormat, &'static str), (Status, String)> {
    match usize::try_from(format).ok().and_then(|i| DISC_FORMATS.get(i)) {
        Some(&format) => Ok(format),
        None => fail(Status::Unsupported, format!("no disc format {format}")),
    }
}

// Errors by name, as the page has always shown them.

fn disc_error(error: DiscError) -> String {
    match error {
        DiscError::TooLarge => "tooLarge".into(),
        DiscError::BadSize => "badSize".into(),
        DiscError::NotDFSImage(shortfalls) => format!("notDFSImage(shortfalls: {shortfalls:?})"),
    }
}

fn uef_error(error: UEFError) -> String {
    match error {
        UEFError::NotUEF => "notUEF".into(),
        UEFError::BadGzip => "badGzip".into(),
        UEFError::Truncated(chunk) => format!("truncated(chunk: {chunk})"),
    }
}

fn csw_error(error: CSWError) -> String {
    match error {
        CSWError::NotCSW => "notCSW",
        CSWError::Unsupported => "unsupported",
        CSWError::BadData => "badData",
    }
    .into()
}

// MARK: Module

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_abi_version() -> i32 {
    ABI_VERSION
}

unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(pointer: *mut c_void);
}

/// Linear memory for the host to pass bytes in: `size` bytes, or null.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_alloc(size: i32) -> *mut c_void {
    if size > 0 { unsafe { malloc(size as usize) } } else { std::ptr::null_mut() }
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_free(pointer: *mut c_void) {
    unsafe { free(pointer) };
}

/// The last error's message (UTF-8), and its length.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_error_ptr() -> *const u8 {
    MODULE.with_borrow(|module| module.error.as_ptr())
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_error_len() -> i32 {
    MODULE.with_borrow(|module| module.error.len() as i32)
}

/// Where the last result's bytes are.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_result_ptr() -> *const u8 {
    MODULE.with_borrow(|module| module.result.as_ptr())
}

// MARK: Machines

/// A new Electron, without ROMs: give it its OS and BASIC (and the expansions' ROMs) with elk_set_rom, then elk_power_on.
/// Returns its handle (positive).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_create() -> i32 {
    call(|module| {
        if module.machines.len() >= limits::MACHINES {
            return fail(Status::LimitReached, format!("at most {} machines", limits::MACHINES));
        }
        loop {
            module.next_handle = module.next_handle.checked_add(1).unwrap_or(1);
            if !module.machines.contains_key(&module.next_handle) {
                break;
            }
        }
        module.machines.insert(module.next_handle, WasmMachine::new());
        Ok(module.next_handle)
    })
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_release(handle: i32) -> i32 {
    call(|module| {
        module.machine(handle)?;
        module.machines.remove(&handle);
        Ok(0)
    })
}

/// Puts a ROM in the configuration: `which` 0 the OS, 1 BASIC, 2 the Plus 1's, 3 the Plus 3's ADFS, 4 ACP's DFS, 5 the Master
/// RAM Board's OS, 6 the Sound Expansion's, 7 the Tube's client (an empty ROM removes it). The OS and BASIC must be 16K. A
/// machine that's on is power cycled.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_set_rom(handle: i32, which: i32, pointer: *const u8, count: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        let Some(rom) = (unsafe { bytes(pointer, count, limits::ROM_BYTES) }) else {
            return fail(Status::BadData, "a ROM is at most 16K");
        };
        let optional = (!rom.is_empty()).then(|| rom.into());
        let roms = &mut m.configuration.roms;
        match which {
            0 | 1 => {
                if rom.len() != limits::ROM_BYTES {
                    return fail(Status::BadData, "the OS and BASIC must be 16K");
                }
                *(if which == 0 { &mut roms.os } else { &mut roms.basic }) = rom.into();
            }
            2 => roms.plus1 = optional,
            3 => roms.adfs = optional,
            4 => roms.dfs = optional,
            5 => roms.mrb_os = optional,
            6 => roms.sound_expansion = optional,
            7 => roms.tube_client = optional,
            _ => return fail(Status::InvalidArgument, format!("no ROM {which}")),
        }
        if m.machine.is_some() {
            m.power_on();
        }
        Ok(0)
    })
}

/// What's fitted: `memory` 0 none, 1 a Turbo board, 2 the Master RAM Board in Turbo mode, 3 in 64K (shadow) mode; `plus1` 0 or
/// 1; `plus3` 0 none, 1 with ADFS, 2 with ADFS and ACP's DFS. A machine that's on is power cycled (tape and discs stay in, as
/// far as there are drives for them).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_configure(handle: i32, memory: i32, plus1: i32, plus3: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        let Some(&memory) = usize::try_from(memory).ok().and_then(|i| MemoryUpgrade::ALL.get(i)) else {
            return fail(Status::InvalidArgument, format!("no memory upgrade {memory}"));
        };
        if !(0..=1).contains(&plus1) || !(0..=2).contains(&plus3) {
            return fail(Status::InvalidArgument, "plus1 0-1, plus3 0-2");
        }
        m.configuration.memory = memory;
        m.configuration.plus1 = plus1 == 1;
        m.configuration.plus3 = match plus3 {
            0 => None,
            1 => Some(DiscFilingSystem::ADFS),
            _ => Some(DiscFilingSystem::ADFSAndDFS),
        };
        if m.machine.is_some() {
            m.power_on();
        }
        Ok(0)
    })
}

/// Switches on (or power cycles) the machine. The tape and discs stay in.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_power_on(handle: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        let Configuration { roms, plus1, plus3, .. } = &m.configuration;
        if roms.os.len() != limits::ROM_BYTES || roms.basic.len() != limits::ROM_BYTES {
            return fail(Status::NotReady, "no OS or BASIC ROM");
        }
        if *plus1 && roms.plus1.is_none() {
            return fail(Status::NotReady, "the Plus 1 needs its ROM");
        }
        if plus3.is_some() && roms.adfs.is_none() {
            return fail(Status::NotReady, "the Plus 3 needs ADFS");
        }
        if *plus3 == Some(DiscFilingSystem::ADFSAndDFS) && roms.dfs.is_none() {
            return fail(Status::NotReady, "no DFS ROM");
        }
        m.power_on();
        Ok(0)
    })
}

/// 0: power cycle; 1: Break; 2: Shift-Break (boots the disc).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_reset(handle: i32, kind: i32) -> i32 {
    call(|module| {
        let machine = module.running(handle)?;
        match kind {
            0 => module.machine(handle)?.power_on(),
            1 => machine.press_break(),
            2 => machine.break_holding(ElkKey::SHIFT),
            _ => return fail(Status::InvalidArgument, format!("no reset {kind}")),
        }
        Ok(0)
    })
}

// MARK: Running

/// Runs up to `cycles` 2MHz cycles (at most 20,000,000). Returns how many ran.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_run(handle: i32, cycles: i32) -> i32 {
    call(|module| {
        if !(0..=limits::RUN_CYCLES).contains(&cycles) {
            return fail(Status::InvalidArgument, format!("run 0-{} cycles", limits::RUN_CYCLES));
        }
        Ok(module.running(handle)?.run(cycles as u64) as i32)
    })
}

/// 2MHz cycles since power on (exact to 2^53).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_cycles(handle: i32) -> f64 {
    MODULE.with_borrow_mut(|module| module.running(handle).map_or(-1.0, |machine| machine.cycles() as f64))
}

/// Bits: 1 on, 2 stopped by the debugger, 4 Caps Lock light, 8 cassette motor, 16 disc drive light. Or a negative status.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_status(handle: i32) -> i32 {
    call(|module| {
        let Some(machine) = &module.machine(handle)?.machine else { return Ok(0) };
        let lights = machine.lights();
        let bits = [true, machine.is_stopped_by_debugger(), lights.caps_lock, lights.cassette_motor, lights.disc];
        Ok(bits.iter().enumerate().map(|(bit, &on)| i32::from(on) << bit).sum())
    })
}

// MARK: Input

/// Presses (`down` 1) or releases (0) the key at `code` in the keyboard matrix: bit << 4 | column (columns 0-13, bits 0-3), as
/// ElkKey has it; 0x7F is Break. It happens at the current cycle, before the next elk_run.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_set_key(handle: i32, code: i32, down: i32) -> i32 {
    call(|module| {
        if !(code == 0x7F || (0..0x40).contains(&code) && code & 0x0F <= 13) {
            return fail(Status::InvalidArgument, format!("no key {code}"));
        }
        module.running(handle)?.set_key(ElkKey(code as u8), down != 0);
        Ok(0)
    })
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_release_all_keys(handle: i32) -> i32 {
    call(|module| {
        module.running(handle)?.release_all_keys();
        Ok(0)
    })
}

/// Types UTF-8 text through the keyboard, a key at a time from now, as the machine runs ("\n" is Return).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_type(handle: i32, pointer: *const u8, count: i32) -> i32 {
    call(|module| {
        let Some(text) = (unsafe { bytes(pointer, count, limits::TEXT_BYTES) }) else {
            return fail(Status::InvalidArgument, "text too long");
        };
        module.running(handle)?.type_text(&String::from_utf8_lossy(text));
        Ok(0)
    })
}

/// 1 while typed text is still going in.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_is_typing(handle: i32) -> i32 {
    call(|module| Ok(module.running(handle)?.is_typing().into()))
}

/// Joystick 0 or 1 (the Plus 1's): `x` and `y` from -1 (left, down) to 1 (right, up), and the fire button. It stays as set,
/// through power cycles, until set again.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_set_joystick(handle: i32, index: i32, x: f64, y: f64, fire: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        if index != 0 && index != 1 {
            return fail(Status::InvalidArgument, format!("no joystick {index}"));
        }
        if !x.is_finite() || !y.is_finite() {
            return fail(Status::InvalidArgument, "not a position");
        }
        let stick = Joystick { x: x.clamp(-1.0, 1.0), y: y.clamp(-1.0, 1.0), fire: fire != 0 };
        m.joysticks[index as usize] = stick;
        if let Some(machine) = &mut m.machine {
            machine.set_joystick(index as usize, stick.x, stick.y, stick.fire);
        }
        Ok(0)
    })
}

// MARK: Tape

/// Puts a tape in the cassette recorder: `format` 0 UEF, 1 CSW.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_insert_tape(handle: i32, format: i32, pointer: *const u8, count: i32) -> i32 {
    call(|module| {
        if !(0..=1).contains(&format) {
            return fail(Status::Unsupported, format!("no tape format {format}"));
        }
        let Some(file) = (unsafe { bytes(pointer, count, limits::TAPE_BYTES) }) else {
            return fail(Status::BadData, "the tape is too big");
        };
        let machine = module.running(handle)?;
        let tape = if format == 0 {
            uef::tape(file).map_err(|e| format!("not a UEF tape: {}", uef_error(e)))
        } else {
            csw::tape(file).map_err(|e| format!("not a CSW tape: {}", csw_error(e)))
        };
        machine.insert_tape(Some(tape.map_err(|message| (Status::BadData, message))?));
        Ok(0)
    })
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_eject_tape(handle: i32) -> i32 {
    call(|module| {
        module.running(handle)?.insert_tape(None);
        Ok(0)
    })
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_rewind_tape(handle: i32) -> i32 {
    call(|module| {
        module.running(handle)?.rewind_tape();
        Ok(0)
    })
}

/// How far through the tape it is, in seconds (-1 if there's none).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_tape_elapsed(handle: i32) -> f64 {
    MODULE.with_borrow_mut(|module| {
        module.running(handle).ok().and_then(|m| m.tape()).map_or(-1.0, |tape| tape.elapsed())
    })
}

/// The tape's length, in seconds (-1 if there's none).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_tape_duration(handle: i32) -> f64 {
    MODULE.with_borrow_mut(|module| {
        module.running(handle).ok().and_then(|m| m.tape()).map_or(-1.0, |tape| tape.duration())
    })
}

// MARK: Discs

/// Puts a disc image in drive 0 or 1 (it needs a Plus 3). `format`: 0 .ssd, 1 .dsd (both need ACP's DFS), 2 .adf, 3 .adl.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_insert_disc(handle: i32, drive: i32, format: i32, pointer: *const u8, count: i32) -> i32 {
    call(|module| {
        let drive = check_drive(drive)?;
        let (format, name) = disc_format(format)?;
        let Some(image) = (unsafe { bytes(pointer, count, limits::DISC_BYTES) }) else {
            return fail(Status::BadData, "disc image too big");
        };
        let machine = module.running(handle)?;
        if drive >= machine.drives().len() {
            return fail(Status::NotReady, format!("there's no drive {drive}: fit a Plus 3"));
        }
        match Disc::from_image(image, format) {
            Ok(disc) => {
                let _ = machine.insert_disc(Some(disc), drive);
                Ok(0)
            }
            Err(e) => fail(Status::BadData, format!("not a .{name} image: {}", disc_error(e))),
        }
    })
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_eject_disc(handle: i32, drive: i32) -> i32 {
    call(|module| {
        let drive = check_drive(drive)?;
        // (With no drives, there's nothing to take out.)
        let _ = module.running(handle)?.insert_disc(None, drive);
        Ok(0)
    })
}

/// The disc in a drive, with anything the Electron wrote to it, as an image in the result buffer. Returns its length.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_export_disc(handle: i32, drive: i32, format: i32) -> i32 {
    call(|module| {
        let drive = check_drive(drive)?;
        let (format, name) = disc_format(format)?;
        let Some(disc) = module.running(handle)?.drives().get(drive).and_then(|drive| drive.disc()) else {
            return fail(Status::InvalidArgument, format!("drive {drive} is empty"));
        };
        match disc.to_image(format) {
            Ok(image) => module.set_result(image),
            Err(e) => fail(Status::Unsupported, format!("the disc won't make a .{name} image: {}", disc_error(e))),
        }
    })
}

// MARK: Video

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_video_width() -> i32 {
    TVOutput::WIDTH as i32
}

#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_video_height() -> i32 {
    TVOutput::HEIGHT as i32
}

/// Complete frames so far (one per vertical retrace).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_video_frame_count(handle: i32) -> i32 {
    call(|module| Ok(module.machine(handle)?.with_tv(|tv| (tv.frame_count() & 0x7FFF_FFFF) as i32)))
}

/// The last complete frame: width x height RGBA8 pixels (bytes R, G, B, 255), rows top to bottom, no padding. The pointer is
/// the machine's own buffer: valid until it's released, rewritten by the next call.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_video_frame(handle: i32) -> *const u32 {
    let mut frame = std::ptr::null();
    call(|module| {
        frame = module.machine(handle)?.frame_rgba();
        Ok(0)
    });
    frame
}

/// FNV-1a of the last frame's pixels, for comparing hosts.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_video_frame_hash(handle: i32) -> u32 {
    MODULE.with_borrow_mut(|module| module.machine(handle).map_or(0, |m| m.frame_hash()))
}

/// The screen's text, UTF-8 lines separated by "\n", in the result buffer. Returns its length.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_screen_text(handle: i32) -> i32 {
    call(|module| {
        let text = module.running(handle)?.screen_text().join("\n");
        module.set_result(text.into_bytes())
    })
}

// MARK: Sound

/// Starts the machine making sound, mono, at `rate` samples a second (8,000-192,000), for elk_audio_read to take; 0 stops it.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_audio_start(handle: i32, rate: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        if rate != 0 && !(8000..=192_000).contains(&rate) {
            return fail(Status::InvalidArgument, "a rate of 8,000-192,000");
        }
        m.set_audio((rate != 0).then_some(rate));
        Ok(0)
    })
}

/// Takes up to `count` samples (32-bit floats, -1 to 1) made since the last call, into `out`. Returns how many. Samples not
/// taken within two seconds are dropped.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_audio_read(handle: i32, out: *mut f32, count: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        if count < 0 || count != 0 && out.is_null() {
            return fail(Status::InvalidArgument, "no buffer");
        }
        let Some((_, ring)) = &m.audio else { return Ok(0) };
        let count = (count as usize).min(ring.count());
        if count == 0 {
            return Ok(0);
        }
        // (The caller's buffer needn't hold anything yet.)
        unsafe { out.write_bytes(0, count) };
        Ok(ring.read(unsafe { std::slice::from_raw_parts_mut(out, count) }) as i32)
    })
}

// MARK: Save states

/// The whole machine (its configuration and ROMs, tape, discs and every device) as a save state, MacElk's .elkstate format
/// uncompressed, in the result buffer. Returns its length.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_save_state(handle: i32) -> i32 {
    call(|module| match SaveStateFile::new(module.running(handle)?, SystemTime::now().into()).portable_data() {
        Ok(data) if data.len() > limits::STATE_BYTES => fail(Status::LimitReached, "the state is too big"),
        Ok(data) => module.set_result(data),
        Err(e) => fail(Status::Unsupported, format!("couldn't save the state: {e}")),
    })
}

/// Replaces the machine with the one in a save state (from elk_save_state; the Mac app's are compressed, which this build can't
/// read).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub unsafe extern "C" fn elk_restore_state(handle: i32, pointer: *const u8, count: i32) -> i32 {
    call(|module| {
        let m = module.machine(handle)?;
        let Some(data) = (unsafe { bytes(pointer, count, limits::STATE_BYTES) }) else {
            return fail(Status::BadData, "the state is too big");
        };
        let restored = match SaveStateFile::read(data) {
            Ok(file) => m.restore(file).map_err(|e| e.to_string()),
            Err(FileError::NotASaveState) => Err("notASaveState".to_owned()),
            Err(e) => Err(e.to_string()),
        };
        match restored {
            Ok(()) => Ok(0),
            Err(e) => fail(Status::BadData, format!("not a save state this page can restore: {e}")),
        }
    })
}

/// What the configuration has fitted (after elk_restore_state, say): memory | plus1 << 4 | plus3 << 8, as elk_configure takes
/// them.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn elk_hardware(handle: i32) -> i32 {
    call(|module| {
        let c = &module.machine(handle)?.configuration;
        let memory = MemoryUpgrade::ALL.iter().position(|&m| m == c.memory).unwrap_or(0) as i32;
        let plus3 = match c.plus3 {
            None => 0,
            Some(DiscFilingSystem::ADFS) => 1,
            Some(DiscFilingSystem::ADFSAndDFS) => 2,
        };
        Ok(memory | i32::from(c.plus1) << 4 | plus3 << 8)
    })
}

/// The ABI, called as the browser calls it (web/src/elk-wasm.ts): ROMs passed in as bytes, results read from the result buffer.
#[cfg(test)]
mod tests {
    use super::*;

    const ROMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../Sources/ElkROMs/ROMs/");

    fn result(length: i32) -> Vec<u8> {
        assert!(length >= 0, "{}", error_text());
        unsafe { std::slice::from_raw_parts(elk_result_ptr(), length as usize) }.to_vec()
    }

    fn error_text() -> String {
        let text = unsafe { std::slice::from_raw_parts(elk_error_ptr(), elk_error_len() as usize) };
        String::from_utf8_lossy(text).into_owned()
    }

    fn type_text(h: i32, text: &str) {
        assert_eq!(unsafe { elk_type(h, text.as_ptr(), text.len() as i32) }, 0);
    }

    fn run(h: i32, times: usize) {
        for _ in 0..times {
            elk_run(h, 200_000);
        }
    }

    fn screen(h: i32) -> String {
        String::from_utf8(result(elk_screen_text(h))).unwrap()
    }

    /// An Electron with the bundled ROMs, `plus3` 0-2, switched on and run to BASIC's prompt.
    fn make_machine(plus1: i32, plus3: i32) -> i32 {
        let h = elk_create();
        assert!(h > 0);
        assert_eq!(elk_power_on(h), Status::NotReady as i32);
        for (which, name) in ["os100", "basic2", "plus1-100", "adfs100", "acp-dfs220"].iter().enumerate() {
            let rom = std::fs::read(format!("{ROMS}{name}.rom")).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(unsafe { elk_set_rom(h, which as i32, rom.as_ptr(), rom.len() as i32) }, 0);
        }
        assert_eq!(elk_configure(h, 0, plus1, plus3), 0);
        assert_eq!(elk_power_on(h), 0, "{}", error_text());
        run(h, 15);
        h
    }

    #[test]
    fn boots_types_and_draws() {
        let h = make_machine(0, 0);
        assert!(screen(h).contains("Acorn Electron"));
        assert_eq!(elk_status(h) & 1, 1);
        type_text(h, "PRINT 6*7\n");
        run(h, 10);
        assert_eq!(elk_is_typing(h), 0);
        assert!(screen(h).contains("42"));
        assert!(elk_video_frame_count(h) > 0);
        assert!(!elk_video_frame(h).is_null());
        assert!(elk_video_width() == 736 && elk_video_height() == 576);
        elk_release(h);
    }

    #[test]
    fn checks_its_inputs() {
        assert_eq!(elk_run(9999, 10), Status::InvalidHandle as i32);
        let h = elk_create();
        assert_eq!(elk_run(h, 10), Status::NotReady as i32);
        assert_eq!(unsafe { elk_set_rom(h, 0, [1, 2, 3].as_ptr(), 3) }, Status::BadData as i32);
        assert_eq!(unsafe { elk_set_rom(h, 9, std::ptr::null(), 0) }, Status::InvalidArgument as i32);
        assert_eq!(elk_configure(h, 7, 0, 0), Status::InvalidArgument as i32);
        assert_eq!(elk_set_key(h, 0x0E, 1), Status::InvalidArgument as i32);
        elk_release(h);
    }

    #[test]
    fn loads_a_tape() {
        let h = make_machine(0, 0);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../Tests/ElkCoreTests/Resources/tapes/pugwash.uef");
        let tape = std::fs::read(path).unwrap();
        assert_eq!(unsafe { elk_insert_tape(h, 0, tape.as_ptr(), tape.len() as i32) }, 0, "{}", error_text());
        assert!(elk_tape_duration(h) > 0.0);
        type_text(h, "CHAIN \"\"\n");
        let mut saw_motor = false;
        for _ in 0..400 {
            run(h, 1);
            saw_motor |= elk_status(h) & 8 != 0;
            if screen(h).contains("Pugwash Tune") {
                break;
            }
        }
        assert!(saw_motor);
        assert!(screen(h).contains("Pugwash Tune"));
        assert!(elk_tape_elapsed(h) > 0.0);
        elk_release(h);
    }

    #[test]
    fn discs_need_a_plus3_and_stay_through_a_power_cycle() {
        let plain = make_machine(0, 0);
        let mut ssd = vec![0; 200 * 1024];
        assert_eq!(unsafe { elk_insert_disc(plain, 0, 0, ssd.as_ptr(), ssd.len() as i32) }, Status::NotReady as i32);
        elk_release(plain);

        let h = make_machine(1, 2);
        ssd[0x107] = 0x20; // 800 sectors
        ssd[0x106] = 0x03;
        assert_eq!(unsafe { elk_insert_disc(h, 0, 0, ssd.as_ptr(), ssd.len() as i32) }, 0, "{}", error_text());
        assert_eq!(elk_reset(h, 0), 0);
        assert!(elk_export_disc(h, 0, 0) > 0, "{}", error_text());
        elk_release(h);
    }

    #[test]
    fn saves_and_restores_state() {
        let h = make_machine(0, 0);
        type_text(h, "A%=1234\n");
        run(h, 10);
        let state = result(elk_save_state(h));
        assert!(!state.is_empty());

        let other = make_machine(0, 0);
        assert_eq!(unsafe { elk_restore_state(other, state.as_ptr(), state.len() as i32) }, 0, "{}", error_text());
        type_text(other, "PRINT A%\n");
        run(other, 10);
        assert!(screen(other).contains("1234"));
        elk_release(h);
        elk_release(other);
    }

    #[test]
    fn makes_sound() {
        let h = make_machine(0, 0);
        assert_eq!(elk_audio_start(h, 48_000), 0);
        type_text(h, "VDU 7\n");
        run(h, 5);
        let mut samples = vec![0.0; 48_000];
        let n = unsafe { elk_audio_read(h, samples.as_mut_ptr(), 48_000) };
        assert!(n > 0);
        assert!(samples[..n as usize].iter().any(|&s| s != 0.0));
        elk_release(h);
    }
}
