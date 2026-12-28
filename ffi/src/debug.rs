//! The debugger, and looking inside the machine.

use elk_core::cpu::{M6502Disassembler, Variant};
use elk_core::debug::debugger::{TraceEntry, os_entry_name};
use elk_core::debug::{Breakpoint, DebugSnapshot, DebugView, RunCommand, StopReason};
use elk_core::machine::Electron;

use crate::support::{Bytes, from_plist, slice_mut, text};

/// Why the debugger stopped the machine: `kind` 0 it hasn't, 1 a breakpoint (the rest is about it), 2 a step finished, 3 it
/// was asked to.
#[repr(C)]
#[derive(Default)]
pub struct Stop {
    id: i64,
    address: u16,
    kind: u8,
    access: u8,
}

impl From<Option<StopReason>> for Stop {
    fn from(reason: Option<StopReason>) -> Self {
        match reason {
            None => Stop::default(),
            Some(StopReason::Breakpoint { id, address, kind }) => Stop { id, address, kind: 1, access: kind },
            Some(StopReason::Stepped) => Stop { kind: 2, ..Default::default() },
            Some(StopReason::Requested) => Stop { kind: 3, ..Default::default() },
        }
    }
}

/// Commands by number: continue, step into, over, out, run to an address, pause.
fn command(number: i32, address: u16) -> RunCommand {
    match number {
        1 => RunCommand::StepInto,
        2 => RunCommand::StepOver,
        3 => RunCommand::StepOut,
        4 => RunCommand::RunTo(address),
        5 => RunCommand::Pause,
        _ => RunCommand::Continue,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_create(m: &mut Electron) {
    m.create_debugger();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_exists(m: &Electron) -> bool {
    m.debugger().is_some()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_stop(m: &Electron) -> Stop {
    m.debugger().and_then(|d| d.stop_reason()).into()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_stop_count(m: &Electron) -> i64 {
    m.debugger().map_or(0, |d| d.stop_count())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_is_running_command(m: &Electron) -> bool {
    m.debugger().is_some_and(|d| d.is_running_command())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_is_stopped(m: &Electron) -> bool {
    m.is_stopped_by_debugger()
}

/// Whether it's looking at every bus access.
#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_is_watching(m: &Electron) -> bool {
    m.is_debugger_watching()
}

// MARK: Breakpoints

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_breakpoints(m: &Electron) -> Bytes {
    Bytes::plist(&m.debugger().map_or(&[][..], |d| d.breakpoints()))
}

/// Adds a breakpoint, and gives it back with its ID; or an error, if its condition doesn't parse.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_add(
    m: &mut Electron,
    breakpoint: *const u8,
    length: usize,
    error: *mut Bytes,
) -> Bytes {
    let breakpoint: Result<Breakpoint, _> = unsafe { from_plist(breakpoint, length) };
    let added = breakpoint.map_err(|e| e.to_string()).and_then(|b| m.add_breakpoint(&b).map_err(|e| e.0));
    match added {
        Ok(added) => Bytes::plist(&added),
        Err(e) => {
            unsafe { Bytes::report(error, e) };
            Bytes::NONE
        }
    }
}

/// Replaces a breakpoint; false, with an error, if its condition doesn't parse.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_update(
    m: &mut Electron,
    breakpoint: *const u8,
    length: usize,
    error: *mut Bytes,
) -> bool {
    let breakpoint: Result<Breakpoint, _> = unsafe { from_plist(breakpoint, length) };
    let updated = breakpoint.map_err(|e| e.to_string()).and_then(|b| m.update_breakpoint(&b).map_err(|e| e.0));
    updated.map_err(|e| unsafe { Bytes::report(error, e) }).is_ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_remove(m: &mut Electron, id: i64) {
    m.remove_breakpoint(id);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_remove_all(m: &mut Electron) {
    m.remove_all_breakpoints();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_toggle(m: &mut Electron, address: u16) {
    m.toggle_breakpoint(address);
}

/// Takes on another machine's debugger's breakpoints and tracing.
#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_adopt(m: &mut Electron, other: &Electron) {
    if let Some(debugger) = other.debugger() {
        m.adopt_debugger(debugger);
    }
}

// MARK: Running

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_resume(m: &mut Electron) {
    m.debug_resume();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_begin(m: &mut Electron, number: i32, address: u16) {
    m.debug_begin(command(number, address));
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_pause(m: &mut Electron) {
    m.debug_pause();
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_run(m: &mut Electron, number: i32, address: u16, max_cycles: u64) -> Stop {
    m.debug_run(command(number, address), max_cycles).into()
}

// MARK: Tracing

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Trace {
    cycle: u64,
    pc: u16,
    a: u8,
    x: u8,
    y: u8,
    s: u8,
    p: u8,
    length: u8,
    bytes: [u8; 3],
}

impl From<TraceEntry> for Trace {
    fn from(e: TraceEntry) -> Self {
        Trace { cycle: e.cycle, pc: e.pc, a: e.a, x: e.x, y: e.y, s: e.s, p: e.p, length: e.length, bytes: e.bytes }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_set_tracing(m: &mut Electron, capacity: usize) {
    m.set_tracing(capacity);
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_is_tracing(m: &Electron) -> bool {
    m.debugger().is_some_and(|d| d.is_tracing())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_trace_count(m: &Electron) -> usize {
    m.debugger().map_or(0, |d| d.trace().count())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_trace_capacity(m: &Electron) -> usize {
    m.debugger().map_or(1, |d| d.trace().capacity())
}

/// Copies the newest `count` entries, oldest first, and says how many there were.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_trace(m: &Electron, entries: *mut Trace, count: usize) -> usize {
    let last = m.debugger().map_or(Vec::new(), |d| d.trace().last(count));
    for (to, from) in unsafe { slice_mut(entries, last.len()) }.iter_mut().zip(&last) {
        *to = (*from).into();
    }
    last.len()
}

// MARK: Looking inside

/// Evaluates an expression; false, with an error, if it can't be.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_evaluate(
    m: &Electron,
    expression: *const u8,
    length: usize,
    value: &mut i64,
    error: *mut Bytes,
) -> bool {
    match m.evaluate(&unsafe { text(expression, length) }) {
        Ok(v) => {
            *value = v;
            true
        }
        Err(e) => {
            unsafe { Bytes::report(error, e) };
            false
        }
    }
}

/// A register or flag by name; false if there isn't one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_register(m: &Electron, name: *const u8, length: usize, value: &mut i64) -> bool {
    let register = m.register(&unsafe { text(name, length) });
    *value = register.unwrap_or(0);
    register.is_some()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_set_register(
    m: &mut Electron,
    name: *const u8,
    length: usize,
    value: i64,
    error: *mut Bytes,
) -> bool {
    let set = m.set_register(&unsafe { text(name, length) }, value);
    set.map_err(|e| unsafe { Bytes::report(error, e) }).is_ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_instruction_address(m: &Electron) -> u16 {
    m.instruction_address()
}

/// What's on the stack, top first. (It's in page 1, at the top: the first is at &200 less how many there are.)
#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_stack(m: &Electron, first: &mut u16) -> Bytes {
    let stack = m.stack_contents();
    *first = stack.first().map_or(0, |(address, _)| *address);
    stack.into_iter().map(|(_, value)| value).collect::<Vec<u8>>().into()
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_hardware(m: &Electron) -> Bytes {
    Bytes::plist(&m.hardware_state())
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_debug_rom_page_name(m: &Electron, page: u8) -> Bytes {
    m.rom_page_name(page).into()
}

/// Everything a debugger window shows, for a `DebugView`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn elk_debug_snapshot(m: &mut Electron, view: *const u8, length: usize) -> Bytes {
    let view: DebugView = unsafe { from_plist(view, length) }.unwrap_or_default();
    Bytes::plist(&DebugSnapshot::new(m, &view))
}

#[unsafe(no_mangle)]
pub extern "C" fn elk_os_entry_name(address: u16) -> Bytes {
    os_entry_name(address).map(str::to_owned).into()
}

/// Disassembles the instruction with these three bytes (`variant` is 0 NMOS, 1 CMOS, 2 Rockwell), and says how long it is.
#[unsafe(no_mangle)]
pub extern "C" fn elk_disassemble(
    variant: i32,
    address: u16,
    first: u8,
    second: u8,
    third: u8,
    length: &mut i32,
) -> Bytes {
    let variant = match variant {
        1 => Variant::Cmos,
        2 => Variant::Rockwell,
        _ => Variant::Nmos,
    };
    let bytes = [first, second, third];
    let read = |a: u16| bytes.get(a.wrapping_sub(address) as usize).copied().unwrap_or(0);
    let (text, count) = M6502Disassembler::new(variant).disassemble(address, read);
    *length = count as i32;
    text.into()
}
