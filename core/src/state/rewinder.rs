//! Rewind: go back to any cycle in the last minute or so. (As MacBeeb's.)
//!
//! The machine is deterministic, so all that's needed is a snapshot every so often and the inputs since: keys and joysticks
//! are logged with the cycle they arrived on; anything else that changes the machine from outside (typing, loading, poking,
//! discs, tapes, the debugger) takes a fresh snapshot. To reach a cycle, the nearest snapshot before it is restored and run
//! forward, replaying the inputs.
//!
//! Seeking keeps the history, so it's possible to go back and forward again; running on after a seek (or any new input)
//! discards what came after.
//!
//! The machine owns its rewinder, and lends itself to it: while seeking, the rewinder is out of the machine, and the
//! machine's `replaying` is set, when nothing's recorded.

use std::fmt;

use super::electron_state::Snapshot;
use crate::machine::{Electron, ElkKey};
use crate::video::TVOutput;

#[derive(Clone)]
pub struct Point {
    pub cycle: u64,
    /// Events from this sequence number on came after the snapshot.
    next_event: u64,
    pub snapshot: Snapshot,
    /// The TV picture then, at a quarter size (or empty).
    pub thumbnail: Vec<u32>,
}

#[derive(Clone, Copy)]
pub(crate) enum Input {
    Key { key: ElkKey, down: bool },
    Joystick { index: usize, x: f64, y: f64, fire: bool },
    ReleaseAllKeys,
}

#[derive(Clone, Copy)]
struct Event {
    sequence: u64,
    cycle: u64,
    input: Input,
}

pub struct Rewinder {
    /// Cycles between snapshots.
    pub interval: u64,
    /// Snapshots kept.
    pub capacity: usize,
    points: Vec<Point>,
    events: Vec<Event>,
    next_point_cycle: u64,
    next_sequence: u64,
    keyframe_pending: bool,
}

/// It's too early to go back to (all that's kept starts at `earliest`, if there's anything).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeekError {
    pub earliest: Option<u64>,
}

impl fmt::Display for SeekError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.earliest {
            Some(cycle) => write!(f, "can only go back to cycle {cycle}"),
            None => f.write_str("no history yet"),
        }
    }
}

impl Rewinder {
    pub const THUMBNAIL_WIDTH: usize = TVOutput::WIDTH / 4;
    pub const THUMBNAIL_HEIGHT: usize = TVOutput::HEIGHT / 4;

    /// Keeps `seconds` of history, with a snapshot every `interval` seconds.
    fn new(seconds: f64, interval: f64) -> Self {
        Rewinder {
            interval: (interval * 2_000_000.0) as u64,
            capacity: ((seconds / interval) as usize).saturating_add(1).max(2),
            points: Vec::new(),
            events: Vec::new(),
            next_point_cycle: 0,
            next_sequence: 0,
            keyframe_pending: false,
        }
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// The earliest cycle that can be reached.
    pub fn earliest_cycle(&self) -> Option<u64> {
        self.points.first().map(|point| point.cycle)
    }

    // MARK: Recording

    fn record(&mut self, input: Input, now: u64) {
        self.discard_future(now);
        self.events.push(Event { sequence: self.next_sequence, cycle: now, input });
        self.next_sequence += 1;
    }

    fn add_point(&mut self, machine: &Electron) {
        let cycle = machine.cycles;
        self.discard_future(cycle);
        self.next_point_cycle = cycle + self.interval;
        let point = Point {
            cycle,
            next_event: self.next_sequence,
            snapshot: machine.snapshot(),
            thumbnail: thumbnail(machine),
        };
        match self.points.last_mut() {
            Some(last) if last.cycle == cycle => *last = point,
            _ => self.points.push(point),
        }
        if self.points.len() > self.capacity {
            self.points.drain(..self.points.len() - self.capacity);
            let oldest = self.points[0].cycle;
            let gone = self.events.iter().position(|event| event.cycle >= oldest).unwrap_or(self.events.len());
            self.events.drain(..gone);
        }
    }

    /// After a seek, running on starts a new future.
    fn discard_future(&mut self, now: u64) {
        if self.points.last().is_some_and(|last| last.cycle > now) {
            self.points.retain(|point| point.cycle <= now);
        }
        if self.events.last().is_some_and(|last| last.cycle > now) {
            self.events.retain(|event| event.cycle <= now);
        }
        self.next_point_cycle = self.next_point_cycle.min(now + self.interval);
    }

    /// Clears the history (e.g. after loading a save state).
    pub(crate) fn reset(&mut self, now: u64) {
        self.points.clear();
        self.events.clear();
        self.next_point_cycle = now;
        self.keyframe_pending = true;
    }

    // MARK: Seeking

    /// Restores point `index` and runs on to `cycle`, replaying inputs.
    fn replay(&self, machine: &mut Electron, index: usize, cycle: u64) {
        let point = &self.points[index];
        // A point restores into this same machine, so this can't fail.
        let _ = machine.restore(&point.snapshot);
        // The state at a cycle includes the inputs that arrived at it.
        let mut pending =
            self.events.iter().filter(|event| event.sequence >= point.next_event && event.cycle <= cycle).peekable();
        loop {
            let next = pending.peek().map_or(cycle, |event| event.cycle.min(cycle));
            if next > machine.cycles {
                machine.replay(next - machine.cycles);
            }
            if let Some(event) = pending.next_if(|event| event.cycle == machine.cycles) {
                machine.apply(event.input);
                continue;
            }
            if machine.cycles >= cycle {
                break;
            }
        }
    }
}

fn thumbnail(machine: &Electron) -> Vec<u32> {
    let Some(tv) = &machine.tv else { return Vec::new() };
    let tv = tv.lock().unwrap_or_else(|e| e.into_inner());
    let rows = tv.last_frame().as_chunks::<{ TVOutput::WIDTH }>().0.iter().step_by(4);
    rows.flat_map(|row| row.iter().step_by(4).copied()).collect()
}

impl Electron {
    /// Starts keeping rewind history.
    pub fn enable_rewind(&mut self, seconds: f64, interval: f64) {
        let mut rewinder = Rewinder::new(seconds, interval);
        rewinder.reset(self.cycles);
        self.rewinder = Some(Box::new(rewinder));
    }

    /// Rewind history, if it's being kept.
    pub fn rewinder(&self) -> Option<&Rewinder> {
        self.rewinder.as_deref()
    }

    /// Logs an input that's about to be applied.
    pub(crate) fn record(&mut self, input: Input) {
        if !self.replaying
            && let Some(rewinder) = &mut self.rewinder
        {
            rewinder.record(input, self.cycles);
        }
    }

    /// Has a snapshot taken after a change from outside. It's taken when the machine next runs, so a burst of changes (poking
    /// many bytes) takes one.
    pub(crate) fn keyframe(&mut self) {
        if !self.replaying
            && let Some(rewinder) = &mut self.rewinder
        {
            rewinder.keyframe_pending = true;
        }
    }

    pub(crate) fn flush_keyframe(&mut self) {
        if !self.replaying && self.rewinder.as_ref().is_some_and(|rewinder| rewinder.keyframe_pending) {
            self.add_rewind_point();
        }
    }

    /// Called as the machine runs.
    pub(crate) fn tick_rewinder(&mut self) {
        if !self.replaying && self.rewinder.as_ref().is_some_and(|rewinder| self.cycles >= rewinder.next_point_cycle) {
            self.add_rewind_point();
        }
    }

    fn add_rewind_point(&mut self) {
        if let Some(mut rewinder) = self.rewinder.take() {
            rewinder.keyframe_pending = false;
            rewinder.add_point(self);
            self.rewinder = Some(rewinder);
        }
    }

    /// Puts the machine in the state it was in at `cycle` (at most the current cycle, or a later one recorded before a
    /// previous seek).
    pub fn seek(&mut self, cycle: u64) -> Result<(), SeekError> {
        self.flush_keyframe();
        let Some(rewinder) = self.rewinder.take() else { return Err(SeekError { earliest: None }) };
        let result = match rewinder.points.iter().rposition(|point| point.cycle <= cycle) {
            Some(index) => {
                self.replaying = true;
                rewinder.replay(self, index, cycle);
                self.replaying = false;
                Ok(())
            }
            None => Err(SeekError { earliest: rewinder.earliest_cycle() }),
        };
        self.rewinder = Some(rewinder);
        result
    }

    fn apply(&mut self, input: Input) {
        match input {
            Input::Key { key, down } => self.apply_key(key, down),
            Input::Joystick { index, x, y, fire } => self.apply_joystick(index, x, y, fire),
            Input::ReleaseAllKeys => self.apply_release_all_keys(),
        }
    }
}
