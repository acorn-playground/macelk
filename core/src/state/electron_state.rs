use std::fmt;

use serde::{Deserialize, Serialize};

use super::device_state::DeviceState;
use super::{Data, M6502Snapshot};
use crate::machine::input::{KeyEvent, Paste};
use crate::machine::{Electron, ElectronULA};
use crate::tape::Tape;
use crate::tape::tape::TapeState;
use crate::video::VideoUnit;

/// Everything about a running machine, for save states and rewind. Restoring it into a machine with the same configuration
/// continues exactly, cycle for cycle. (ROMs, the TV and audio outputs aren't included; discs and tapes are, with any
/// writes.)
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: i64,

    pub cycles: u64,
    cpu: M6502Snapshot,
    ula: ElectronULA,
    ram: Data,
    #[serde(rename = "fastRAM")]
    fast_ram: Data,
    mrb_mapped: bool,
    #[serde(rename = "inVDUDrivers")]
    in_vdu_drivers: bool,
    stalled: bool,
    #[serde(rename = "stallForRAM")]
    stall_for_ram: bool,
    unit: VideoUnit,
    key_columns: [u8; 14],
    key_events: Vec<KeyEvent>,
    break_held: bool,
    paste: Option<Paste>,
    tape: Option<TapeState>,
    last_motor: bool,
    expansions: Vec<DeviceState>,
}

impl Snapshot {
    pub const CURRENT_VERSION: i64 = 1;

    /// Whether the snapshot has a tape in the recorder.
    pub fn has_tape(&self) -> bool {
        self.tape.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    UnsupportedVersion(i64),
    DifferentExpansions,
    /// It holds something no machine could.
    Damaged,
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "save state version {v} isn't supported"),
            Self::DifferentExpansions => f.write_str("the save state is from a machine with different expansions"),
            Self::Damaged => f.write_str("the save state is damaged"),
        }
    }
}

impl Electron {
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            version: Snapshot::CURRENT_VERSION,
            cycles: self.cycles,
            cpu: self.cpu.snapshot(),
            ula: self.ula.clone(),
            ram: self.ram[..].into(),
            fast_ram: self.fast_ram[..].into(),
            mrb_mapped: self.mrb_mapped,
            in_vdu_drivers: self.in_vdu_drivers,
            stalled: self.stalled,
            stall_for_ram: self.stall_for_ram,
            unit: self.unit,
            key_columns: self.key_columns,
            key_events: self.key_events.iter().cloned().collect(),
            break_held: self.break_held,
            paste: self.paste.clone(),
            tape: self.tape.as_ref().map(Tape::state),
            last_motor: self.last_motor,
            expansions: self.expansions.saved_state(),
        }
    }

    pub fn restore(&mut self, s: &Snapshot) -> Result<(), RestoreError> {
        if s.version != Snapshot::CURRENT_VERSION {
            return Err(RestoreError::UnsupportedVersion(s.version));
        }
        if s.expansions.len() != self.expansions.count() {
            return Err(RestoreError::DifferentExpansions);
        }
        if !s.cpu.is_valid() || !s.ula.is_valid() || s.paste.as_ref().is_some_and(|p| p.index >= p.text.len()) {
            return Err(RestoreError::Damaged);
        }
        self.cycles = s.cycles;
        self.cpu.restore(&s.cpu);
        self.ula = s.ula.clone();
        self.ula.refresh_mode();
        for (memory, saved) in [(&mut self.ram, &s.ram), (&mut self.fast_ram, &s.fast_ram)] {
            let count = saved.len().min(memory.len());
            memory[..count].copy_from_slice(&saved[..count]);
        }
        self.mrb_mapped = s.mrb_mapped;
        self.in_vdu_drivers = s.in_vdu_drivers;
        self.stalled = s.stalled;
        self.stall_for_ram = s.stall_for_ram;
        self.unit = s.unit;
        self.key_columns = s.key_columns;
        self.key_events = s.key_events.iter().cloned().collect();
        self.break_held = s.break_held;
        self.paste = s.paste.clone();
        match (&mut self.tape, &s.tape) {
            (Some(tape), Some(state)) => tape.restore(state),
            (tape, state) => *tape = state.as_ref().map(Tape::from_state),
        }
        self.last_motor = s.last_motor;
        self.last_field_count = self.ula.field_count();
        self.expansions.restore(&s.expansions);
        self.update_opcode_hooks();
        // Restoring from outside starts a new history.
        if !self.replaying
            && let Some(rewinder) = &mut self.rewinder
        {
            rewinder.reset(self.cycles);
        }
        Ok(())
    }
}
