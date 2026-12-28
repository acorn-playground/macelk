//! Breakpoints, watchpoints, stepping and tracing for the Electron's 6502. (After MacBeeb's, without its second processors,
//! BASIC debugger, profiler and symbol files.)
//!
//! The machine calls in only while something is set (an enabled breakpoint, a step in progress, tracing): otherwise
//! `Electron`'s `debug_hooks` is false and an idle debugger costs one test per bus access. Stops happen on the exact cycle:
//! for an execute breakpoint, the cycle the opcode is fetched, so the CPU is about to execute it; for a read or write, the
//! cycle of the access, mid-instruction.
//!
//! A stop is sticky: the machine won't run again until `resume()` (or a new command). Rewind replays are ignored, so going
//! back in time doesn't stop on, or count, breakpoints.
//!
//! The machine owns its debugger. While an access is being looked at, the debugger is out of the machine.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::debug_expression::{DebugExpression, ParseError};
use crate::cpu::{BusAccess, M6502Disassembler, Variant};
use crate::machine::Electron;

/// Kinds of breakpoint, to be ORed.
pub mod kind {
    pub const EXECUTE: u8 = 1;
    pub const READ: u8 = 2;
    pub const WRITE: u8 = 4;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Breakpoint {
    pub id: i64,
    /// See `kind`.
    pub kind: u8,
    pub start: u16,
    pub end: u16,
    /// Only while this paged ROM is selected (for &8000-&BFFF): the ULA's ROM page, 0-15 (10 or 11 is BASIC).
    pub rom_page: Option<u8>,
    /// Only stop when this expression is true (see `DebugExpression`).
    pub condition: Option<String>,
    /// Only stop once hit this many times.
    pub hit_target: Option<i64>,
    pub enabled: bool,
    pub hit_count: i64,
}

impl Breakpoint {
    pub fn new(kind: u8, start: u16) -> Self {
        Breakpoint {
            id: 0,
            kind,
            start,
            end: start,
            rom_page: None,
            condition: None,
            hit_target: None,
            enabled: true,
            hit_count: 0,
        }
    }

    /// Whether the breakpoint's range includes `address` (a range can wrap past &FFFF).
    pub fn covers(&self, address: u16) -> bool {
        address.wrapping_sub(self.start) <= self.end.wrapping_sub(self.start)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    Breakpoint {
        id: i64,
        address: u16,
        kind: u8,
    },
    /// A step (or run to an address) finished.
    Stepped,
    /// Stopped on request (Pause in the debugger).
    Requested,
}

/// What the debugger can have the machine do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunCommand {
    /// Run until a breakpoint.
    Continue,
    /// To the next instruction (into a subroutine or interrupt handler).
    StepInto,
    /// Over a JSR (to the instruction after it, at the same stack depth); otherwise as `StepInto`.
    StepOver,
    /// Until the current subroutine (or interrupt handler) returns: the first instruction with the stack shallower than now.
    StepOut,
    /// Until the CPU is about to execute the instruction at an address.
    RunTo(u16),
    /// To the next instruction, as a stop on request.
    Pause,
}

/// An instruction that ran, with the registers as it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceEntry {
    pub cycle: u64,
    pub pc: u16,
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    /// The instruction's bytes when it ran: the first `length` of them.
    pub bytes: [u8; 3],
    pub length: u8,
}

impl TraceEntry {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }
}

/// The last `capacity` instructions, in a ring.
pub struct TraceBuffer {
    capacity: usize,
    entries: Vec<TraceEntry>,
    next: usize,
}

impl TraceBuffer {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        TraceBuffer { capacity, entries: Vec::with_capacity(capacity.min(4096)), next: 0 }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    fn append(&mut self, entry: TraceEntry) {
        if self.entries.len() < self.capacity {
            self.entries.push(entry);
        } else {
            self.entries[self.next] = entry;
        }
        self.next = (self.next + 1) % self.capacity;
    }

    /// The newest `count` entries, oldest first.
    pub fn last(&self, count: usize) -> Vec<TraceEntry> {
        // (Until the ring's full, `next` is the end of it.)
        let (newer, older) = self.entries.split_at(self.next.min(self.entries.len()));
        let skipped = self.entries.len().saturating_sub(count);
        older.iter().chain(newer).skip(skipped).copied().collect()
    }
}

pub struct Debugger {
    breakpoints: Vec<Breakpoint>,
    next_breakpoint_id: i64,
    conditions: BTreeMap<i64, DebugExpression>,
    /// Per address: the kinds of the enabled breakpoints that cover it, so most accesses are dismissed with one look.
    flags: Box<[u8; 0x10000]>,

    stop_reason: Option<StopReason>,
    stop_count: i64,
    command: Option<RunCommand>,
    step_target: u16,
    step_stack: u8,

    /// Opcode fetches seen (while the hooks are on), and the instruction a data breakpoint last stopped in:
    /// read-modify-write instructions write twice, but one stop per instruction is enough.
    fetches: u64,
    last_data_stop: Option<(u16, u64)>,

    trace: TraceBuffer,
    tracing: bool,
}

impl Default for Debugger {
    fn default() -> Self {
        Debugger {
            breakpoints: Vec::new(),
            next_breakpoint_id: 1,
            conditions: BTreeMap::new(),
            flags: Box::new([0; 0x10000]),
            stop_reason: None,
            stop_count: 0,
            command: None,
            step_target: 0,
            step_stack: 0,
            fetches: 0,
            last_data_stop: None,
            trace: TraceBuffer::new(1),
            tracing: false,
        }
    }
}

impl Debugger {
    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.breakpoints
    }

    pub fn stop_reason(&self) -> Option<StopReason> {
        self.stop_reason
    }

    /// Counts stops, so two in a row for the same reason can be told apart.
    pub fn stop_count(&self) -> i64 {
        self.stop_count
    }

    /// Whether a command from `begin` is still running.
    pub fn is_running_command(&self) -> bool {
        self.command.is_some()
    }

    pub fn trace(&self) -> &TraceBuffer {
        &self.trace
    }

    pub fn is_tracing(&self) -> bool {
        self.tracing
    }

    /// Whether anything needs to see the machine's bus accesses.
    fn wants_hooks(&self) -> bool {
        self.command.is_some() || self.tracing || self.breakpoints.iter().any(|b| b.enabled)
    }

    fn update_flags(&mut self) {
        self.flags.fill(0);
        for b in self.breakpoints.iter().filter(|b| b.enabled) {
            for offset in 0..=b.end.wrapping_sub(b.start) {
                self.flags[b.start.wrapping_add(offset) as usize] |= b.kind;
            }
        }
    }

    fn stop(&mut self, reason: StopReason) {
        if self.stop_reason.is_none() {
            self.stop_reason = Some(reason);
            self.stop_count += 1;
            // Whatever was running is done.
            self.command = None;
        }
    }

    // MARK: Hooks

    /// A CPU bus access.
    fn accessed(&mut self, machine: &Electron, address: u16, access: BusAccess) {
        match access {
            BusAccess::Opcode => self.executing(machine, address),
            BusAccess::Write => self.check(machine, address, kind::WRITE),
            BusAccess::Data | BusAccess::Address => self.check(machine, address, kind::READ),
            _ => {}
        }
    }

    /// The instruction at `address` is about to run.
    fn executing(&mut self, machine: &Electron, address: u16) {
        self.fetches += 1;
        if self.tracing {
            self.trace.append(trace_entry(machine, address));
        }
        self.check(machine, address, kind::EXECUTE);
        let (Some(command), None) = (self.command, self.stop_reason) else { return };
        let stack = machine.cpu.s;
        let finished = match command {
            RunCommand::StepInto | RunCommand::Pause => true,
            RunCommand::StepOver => address == self.step_target && stack >= self.step_stack,
            RunCommand::StepOut => stack > self.step_stack,
            RunCommand::RunTo(_) => address == self.step_target,
            RunCommand::Continue => false,
        };
        if finished {
            self.stop(if command == RunCommand::Pause { StopReason::Requested } else { StopReason::Stepped });
        }
    }

    #[inline]
    fn check(&mut self, machine: &Electron, address: u16, kind: u8) {
        if self.flags[address as usize] & kind != 0 {
            self.check_breakpoints(machine, address, kind);
        }
    }

    fn check_breakpoints(&mut self, machine: &Electron, address: u16, kind: u8) {
        if kind != kind::EXECUTE && self.last_data_stop == Some((address, self.fetches)) {
            return;
        }
        for b in &mut self.breakpoints {
            if !b.enabled || b.kind & kind == 0 || !b.covers(address) {
                continue;
            }
            if let Some(page) = b.rom_page
                && !((0x8000..0xC000).contains(&address) && machine.ula.rom_page() == page)
            {
                continue;
            }
            if let Some(condition) = self.conditions.get(&b.id)
                && condition.is_true(machine) != Ok(true)
            {
                continue;
            }
            b.hit_count += 1;
            if b.hit_target.is_some_and(|target| b.hit_count < target) {
                continue;
            }
            if kind != kind::EXECUTE {
                self.last_data_stop = Some((address, self.fetches));
            }
            let reason = StopReason::Breakpoint { id: b.id, address, kind };
            self.stop(reason);
            return;
        }
    }
}

fn trace_entry(machine: &Electron, address: u16) -> TraceEntry {
    let cpu = &machine.cpu;
    let bytes = std::array::from_fn(|i| machine.peek(address.wrapping_add(i as u16)));
    let length = M6502Disassembler::new(Variant::Nmos).instructions[bytes[0] as usize].length.max(1) as u8;
    TraceEntry { cycle: machine.cycles, pc: address, a: cpu.a, x: cpu.x, y: cpu.y, s: cpu.s, p: cpu.p(), bytes, length }
}

/// The debugger's commands, which are the machine's as they run it.
impl Electron {
    /// The debugger, if it's been used.
    pub fn debugger(&self) -> Option<&Debugger> {
        self.debugger.as_deref()
    }

    /// Does something with the debugger (created on first use), and then has the machine do what it needs.
    fn with_debugger<T>(&mut self, body: impl FnOnce(&mut Debugger) -> T) -> T {
        let debugger = self.debugger.get_or_insert_default();
        let result = body(debugger);
        self.debug_hooks = debugger.wants_hooks();
        result
    }

    /// Makes the debugger, if it isn't there.
    pub fn create_debugger(&mut self) {
        self.with_debugger(|_| {});
    }

    // MARK: Breakpoints

    /// Adds a breakpoint; returns it with its ID. An error if its condition doesn't parse.
    pub fn add_breakpoint(&mut self, breakpoint: &Breakpoint) -> Result<Breakpoint, ParseError> {
        let condition = breakpoint.condition.as_deref().map(DebugExpression::parse).transpose()?;
        Ok(self.with_debugger(|d| {
            let b = Breakpoint { id: d.next_breakpoint_id, hit_count: 0, ..breakpoint.clone() };
            d.next_breakpoint_id += 1;
            d.conditions.extend(condition.map(|condition| (b.id, condition)));
            d.breakpoints.push(b.clone());
            d.update_flags();
            b
        }))
    }

    /// Replaces a breakpoint (the one with the same ID), keeping its hit count.
    pub fn update_breakpoint(&mut self, breakpoint: &Breakpoint) -> Result<(), ParseError> {
        let condition = breakpoint.condition.as_deref().map(DebugExpression::parse).transpose()?;
        self.with_debugger(|d| {
            let Some(b) = d.breakpoints.iter_mut().find(|b| b.id == breakpoint.id) else { return };
            *b = Breakpoint { hit_count: b.hit_count, ..breakpoint.clone() };
            d.conditions.remove(&breakpoint.id);
            d.conditions.extend(condition.map(|condition| (breakpoint.id, condition)));
            d.update_flags();
        });
        Ok(())
    }

    pub fn remove_breakpoint(&mut self, id: i64) {
        self.with_debugger(|d| {
            d.breakpoints.retain(|b| b.id != id);
            d.conditions.remove(&id);
            d.update_flags();
        });
    }

    pub fn remove_all_breakpoints(&mut self) {
        self.with_debugger(|d| {
            d.breakpoints.clear();
            d.conditions.clear();
            d.update_flags();
        });
    }

    /// Adds an execute breakpoint at `address`, or removes the ones there.
    pub fn toggle_breakpoint(&mut self, address: u16) {
        let is_here = |b: &Breakpoint| b.kind == kind::EXECUTE && b.start == address && b.end == address;
        let existing: Vec<i64> =
            self.with_debugger(|d| d.breakpoints.iter().filter(|b| is_here(b)).map(|b| b.id).collect());
        if existing.is_empty() {
            // No condition, so this can't fail.
            let _ = self.add_breakpoint(&Breakpoint::new(kind::EXECUTE, address));
        }
        for id in existing {
            self.remove_breakpoint(id);
        }
    }

    /// Takes on `other`'s breakpoints (with their hit counts) and tracing: the old machine's, when a power cycle or save
    /// state replaces it. Not its stop.
    pub fn adopt_debugger(&mut self, other: &Debugger) {
        self.with_debugger(|d| {
            d.breakpoints.clone_from(&other.breakpoints);
            d.next_breakpoint_id = other.next_breakpoint_id;
            d.conditions.clone_from(&other.conditions);
            if other.tracing {
                d.tracing = true;
                d.trace = TraceBuffer::new(other.trace.capacity);
            }
            d.update_flags();
        });
    }

    // MARK: Running

    /// Clears the stop, so the machine can run.
    pub fn debug_resume(&mut self) {
        self.with_debugger(|d| d.stop_reason = None);
        self.stop_requested = false;
    }

    /// Starts `command` and returns at once: the machine stops when it's done, as it runs normally.
    pub fn debug_begin(&mut self, command: RunCommand) {
        self.debug_resume();
        self.arm(command);
    }

    /// Stops the machine at the next instruction. This runs the machine on to it (a few cycles at most), so it works when
    /// nothing else is running the machine; a CPU that never fetches another instruction (held in reset, or halted) stops
    /// where it is.
    pub fn debug_pause(&mut self) {
        if self.is_stopped_by_debugger() {
            return;
        }
        self.arm(RunCommand::Pause);
        let mut cycles = 0;
        while !self.is_stopped_by_debugger() && cycles < 1000 {
            cycles += self.run(1000 - cycles).max(1);
        }
        self.with_debugger(|d| d.stop(StopReason::Requested));
        self.stop_requested = true;
    }

    /// Runs `command` to its end, for at most `max_cycles`: for scripts and tests (the app uses `debug_begin` and lets the
    /// machine run). Returns why it stopped, or None if the time ran out.
    pub fn debug_run(&mut self, command: RunCommand, max_cycles: u64) -> Option<StopReason> {
        self.debug_begin(command);
        let mut remaining = max_cycles;
        while !self.is_stopped_by_debugger() && remaining > 0 {
            let ran = self.run(remaining.min(20_000));
            remaining = remaining.saturating_sub(ran.max(1));
        }
        self.with_debugger(|d| {
            d.command = None;
            d.stop_reason
        })
    }

    fn arm(&mut self, command: RunCommand) {
        let stack = self.cpu.s;
        let pc = self.instruction_address();
        let is_jsr = self.peek(pc) == 0x20;
        self.with_debugger(|d| {
            d.step_stack = stack;
            d.command = match command {
                RunCommand::Continue => None,
                // JSR: run to the instruction after it, at the same depth.
                RunCommand::StepOver if is_jsr => {
                    d.step_target = pc.wrapping_add(3);
                    Some(command)
                }
                RunCommand::StepOver => Some(RunCommand::StepInto),
                RunCommand::RunTo(address) => {
                    d.step_target = address;
                    Some(command)
                }
                _ => Some(command),
            };
        });
    }

    // MARK: Tracing

    /// Starts (or with 0, stops) recording the last `capacity` instructions.
    pub fn set_tracing(&mut self, capacity: usize) {
        self.with_debugger(|d| {
            d.tracing = capacity > 0;
            d.trace = TraceBuffer::new(capacity);
        });
    }

    /// Evaluates `text` now (for an address typed in the debugger).
    pub fn evaluate(&self, text: &str) -> Result<i64, String> {
        DebugExpression::parse(text).map_err(|e| e.0)?.evaluate(self).map_err(|e| e.0)
    }

    /// A CPU bus access, while `debug_hooks` is set: called once the access has happened (an opcode is on the data bus).
    #[cold]
    #[inline(never)]
    pub(crate) fn debug_accessed(&mut self, address: u16, access: BusAccess) {
        if self.replaying {
            return;
        }
        let Some(mut debugger) = self.debugger.take() else { return };
        let was_stopped = debugger.stop_reason.is_some();
        debugger.accessed(self, address, access);
        if !was_stopped && debugger.stop_reason.is_some() {
            self.stop_requested = true;
            self.debug_hooks = debugger.wants_hooks();
        }
        self.debugger = Some(debugger);
    }
}

/// The OS's entry points, by name, for expressions (`PC == OSWRCH`) and the disassembly.
#[rustfmt::skip]
pub const OS_ENTRY_POINTS: [(&str, u16); 19] = [
    ("OSCLI", 0xFFF7), ("OSBYTE", 0xFFF4), ("OSWORD", 0xFFF1), ("OSWRCH", 0xFFEE), ("OSNEWL", 0xFFE7),
    ("OSASCI", 0xFFE3), ("OSRDCH", 0xFFE0), ("OSFILE", 0xFFDD), ("OSARGS", 0xFFDA), ("OSBGET", 0xFFD7),
    ("OSBPUT", 0xFFD4), ("OSGBPB", 0xFFD1), ("OSFIND", 0xFFCE), ("OSRDRM", 0xFFB9), ("OSEVEN", 0xFFBF),
    ("GSINIT", 0xFFC2), ("GSREAD", 0xFFC5), ("NVRDCH", 0xFFC8), ("NVWRCH", 0xFFCB),
];

/// The OS entry point at `address`, if there is one.
pub fn os_entry_name(address: u16) -> Option<&'static str> {
    OS_ENTRY_POINTS.iter().find(|(_, entry)| *entry == address).map(|(name, _)| *name)
}
