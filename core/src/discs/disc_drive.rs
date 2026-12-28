//! A 5.25" floppy drive: spindle motor, head stepper, index sensor.
//!
//! A port of jsbeeb's disc-drive.js (Matt Godbolt et al., GPLv3), itself translated from beebjit by Chris Evans.
//!
//! The disc turns one 32-pulse word (64us at 300rpm) per rotation step. The controller that owns the drive supplies the
//! time in microseconds and runs each step when `timer` comes due.

use serde::{Deserialize, Serialize};

use super::disc::{Disc, DiscState, Track, ibm};

/// For drive noises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveEvent {
    StartSpinning,
    StopSpinning,
    /// The head is about to take `steps` steps (signed), one every `step_ms`.
    SeekStart {
        steps: i64,
        step_ms: i64,
    },
    /// The head stopped after `steps` of them.
    SeekEnd {
        steps: i64,
    },
}

const REVOLUTION_US: f64 = 200_000.0;
/// scarybeasts' Chinon drive holds the index pulse for about 4ms.
const INDEX_MS: f64 = 4.0;
/// Time constants of the spin-up and spin-down exponentials. A coasting disc stops at `LEAST_SPEED` (about 2s after the
/// motor stops), which is also the speed a restart picks up from.
const SPIN_UP_US: f64 = 150_000.0;
const SPIN_DOWN_US: f64 = 500_000.0;
const LEAST_SPEED: f64 = 0.02;
const AT_SPEED: f64 = 0.9999;

/// Everything about the drive, including the disc in it (see `DiscState` for its size), the head's angle and the
/// spindle's speed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveState {
    disc: Option<DiscState>,
    write_protect_switch: bool,
    tracks_per_step: i64,
    track: i64,
    is_side_upper: bool,
    head_position: i64,
    pulse_position: i64,
    #[serde(rename = "in32usMode")]
    in_32us_mode: bool,
    spinning: bool,
    seek_steps: Option<i64>,
    speed_then: f64,
    speed_time: i64,
    at_full_speed: bool,
    timer: i64,
    step_pulses: i64,
}

pub struct DiscDrive {
    disc: Option<Disc>,
    /// The drive's own write-protect sense, as well as the disc's tab.
    pub write_protect_switch: bool,
    /// What's happened, for drive noises, since `take_events`.
    events: Vec<DriveEvent>,

    tracks_per_step: usize,
    track: usize,
    is_side_upper: bool,
    head_position: usize,
    /// Extra precision for MFM.
    pulse_position: u32,
    in_32us_mode: bool,
    spinning: bool,
    seek_steps: Option<i64>,
    /// Speed (fraction of 300rpm) when the motor last started or stopped, and when.
    speed_then: f64,
    speed_time: i64,
    at_full_speed: bool,

    /// When the next rotation step is due (us); `i64::MAX` when the disc is still.
    pub(crate) timer: i64,
    step_pulses: u32,
}

impl Default for DiscDrive {
    fn default() -> Self {
        DiscDrive {
            disc: None,
            write_protect_switch: false,
            events: Vec::new(),
            tracks_per_step: 1,
            track: 0,
            is_side_upper: false,
            head_position: 0,
            pulse_position: 0,
            in_32us_mode: false,
            spinning: false,
            seek_steps: None,
            speed_then: 0.0,
            speed_time: 0,
            at_full_speed: false,
            timer: i64::MAX,
            step_pulses: 32,
        }
    }
}

impl DiscDrive {
    pub fn disc(&self) -> Option<&Disc> {
        self.disc.as_ref()
    }

    pub fn disc_mut(&mut self) -> Option<&mut Disc> {
        self.disc.as_mut()
    }

    /// What's happened since this was last asked. (The machine asks each time it's run the controller, if the drives are
    /// to be heard.)
    #[inline]
    pub fn take_events(&mut self) -> Vec<DriveEvent> {
        std::mem::take(&mut self.events)
    }

    fn event(&mut self, event: DriveEvent) {
        // (If no one's listening they needn't pile up.)
        if self.events.len() >= 16 {
            self.events.clear();
        }
        self.events.push(event);
    }

    /// 2 for a 40-track drive (or an 80-track one switched to 40), which steps twice for each track the controller
    /// counts.
    pub fn tracks_per_step(&self) -> usize {
        self.tracks_per_step
    }

    pub fn set_tracks_per_step(&mut self, tracks: usize) {
        self.tracks_per_step = tracks.clamp(1, 2);
    }

    /// Where the head is over the 96tpi surface.
    pub fn track(&self) -> usize {
        self.track
    }

    pub fn is_side_upper(&self) -> bool {
        self.is_side_upper
    }

    /// In words; 3125 to a standard track.
    pub fn head_position(&self) -> usize {
        self.head_position
    }

    #[inline]
    pub fn spinning(&self) -> bool {
        self.spinning
    }

    // State

    pub fn state(&self) -> DriveState {
        DriveState {
            disc: self.disc.as_ref().map(Disc::state),
            write_protect_switch: self.write_protect_switch,
            tracks_per_step: self.tracks_per_step as i64,
            track: self.track as i64,
            is_side_upper: self.is_side_upper,
            head_position: self.head_position as i64,
            pulse_position: self.pulse_position as i64,
            in_32us_mode: self.in_32us_mode,
            spinning: self.spinning,
            seek_steps: self.seek_steps,
            speed_then: self.speed_then,
            speed_time: self.speed_time,
            at_full_speed: self.at_full_speed,
            timer: self.timer,
            step_pulses: self.step_pulses as i64,
        }
    }

    /// Restores the drive and its disc. A saved disc goes back into the `Disc` already in the drive if there is one
    /// (keeping its `take_written`), or a new one; a saved empty drive ejects.
    pub fn restore(&mut self, state: &DriveState) {
        match (&state.disc, &mut self.disc) {
            (Some(saved), Some(disc)) => disc.restore(saved),
            (saved, disc) => *disc = saved.as_ref().map(Disc::from_state),
        }
        self.write_protect_switch = state.write_protect_switch;
        self.tracks_per_step = if state.tracks_per_step == 2 { 2 } else { 1 };
        self.track = state.track.clamp(0, ibm::TRACKS_PER_DISC as i64 - 1) as usize;
        self.is_side_upper = state.is_side_upper;
        self.head_position = state.head_position.clamp(0, Track::CAPACITY as i64 - 1) as usize;
        self.pulse_position = if state.pulse_position == 16 { 16 } else { 0 };
        self.in_32us_mode = state.in_32us_mode;
        self.spinning = state.spinning;
        self.seek_steps = state.seek_steps;
        self.speed_then = state.speed_then;
        self.speed_time = state.speed_time;
        self.at_full_speed = state.at_full_speed;
        self.timer = state.timer;
        self.step_pulses = if state.step_pulses == 16 { 16 } else { 32 };
    }

    /// Inserts (or with None, ejects) a disc, and returns the one that was in. Leaves the 40/80 switch following the
    /// disc's layout.
    pub fn insert(&mut self, disc: Option<Disc>) -> Option<Disc> {
        self.check_track_needs_write();
        // Discs differ in track length, so the head keeps its angle.
        let fraction = self.position_fraction();
        self.tracks_per_step = if disc.as_ref().is_some_and(|d| d.is_40_track) { 2 } else { 1 };
        let old = std::mem::replace(&mut self.disc, disc);
        self.set_position_fraction(fraction);
        old
    }

    pub fn write_protected(&self) -> bool {
        self.write_protect_switch || self.disc.as_ref().is_some_and(|d| d.write_protected)
    }

    /// The track the controller believes the head is on.
    pub fn logical_track(&self) -> usize {
        self.track / self.tracks_per_step
    }

    #[inline]
    pub fn track_length(&self) -> usize {
        self.disc.as_ref().map_or(ibm::BYTES_PER_TRACK, |d| d.track_length(self.is_side_upper, self.track))
    }

    pub fn index_pulse(&self) -> bool {
        // With no disc the drive asserts index all the time. (The 8271 needs over 0.5us; drives give milliseconds.)
        self.disc.is_none()
            || (self.head_position as f64) < self.track_length() as f64 * INDEX_MS / (REVOLUTION_US / 1000.0)
    }

    fn position_fraction(&self) -> f64 {
        (self.head_position as f64 + self.pulse_position as f64 / 32.0) / self.track_length() as f64
    }

    fn set_position_fraction(&mut self, fraction: f64) {
        self.head_position = (self.track_length() as f64 * fraction) as usize;
        self.pulse_position = 0;
    }

    fn position_time(&self) -> i64 {
        (self.position_fraction() * REVOLUTION_US) as i64
    }

    /// Speed as a fraction of 300rpm.
    fn speed(&mut self, now: i64) -> f64 {
        if self.at_full_speed {
            return 1.0;
        }
        let elapsed = now.wrapping_sub(self.speed_time) as f64;
        let speed = if self.spinning {
            1.0 - (1.0 - self.speed_then) * (-elapsed / SPIN_UP_US).exp()
        } else {
            self.speed_then * (-elapsed / SPIN_DOWN_US).exp()
        };
        if speed > AT_SPEED {
            self.at_full_speed = self.spinning;
            return 1.0;
        }
        speed.max(LEAST_SPEED)
    }

    fn note_speed(&mut self, now: i64) {
        self.speed_then = self.speed(now);
        self.speed_time = now;
        self.at_full_speed = false;
    }

    pub fn start_spinning(&mut self, now: i64) {
        if self.spinning {
            return;
        }
        self.note_speed(now);
        self.spinning = true;
        self.event(DriveEvent::StartSpinning);
        if self.timer == i64::MAX {
            self.timer = now + 1;
        }
    }

    pub fn stop_spinning(&mut self, now: i64) {
        if !self.spinning {
            return;
        }
        self.note_speed(now);
        self.spinning = false;
        self.event(DriveEvent::StopSpinning);
    }

    /// First half of a rotation step: the pulses under the head, and how many, if the motor is on (a coasting disc turns
    /// but nothing reads it).
    pub fn rotation_pulses(&mut self, now: i64) -> Option<(u32, u32)> {
        self.timer = i64::MAX;
        self.step_pulses = if self.pulse_position == 16 || self.in_32us_mode { 16 } else { 32 };
        if !self.spinning {
            return None;
        }
        let mut pulses =
            self.disc.as_ref().map_or(0, |d| d.read_pulses(self.is_side_upper, self.track, self.head_position));
        if self.step_pulses == 16 {
            if self.pulse_position == 0 {
                pulses >>= 16;
            }
            pulses &= 0xFFFF;
        }
        // An empty patch of disc makes the head amplifier hunt for a signal in the noise: inconsistent but deterministic
        // weak bits.
        if pulses == 0 {
            pulses = Self::quasi_random_pulses(now);
        }
        Some((pulses, self.step_pulses))
    }

    /// Second half: moves the disc on and schedules the next step.
    pub fn advance_rotation(&mut self, now: i64) {
        let this_time = self.position_time();
        if self.step_pulses == 16 && self.pulse_position == 0 {
            self.pulse_position = 16;
        } else {
            self.pulse_position = 0;
            self.head_position += 1;
        }
        let next_time = self.position_time();
        if self.head_position >= self.track_length() {
            self.head_position = 0;
            self.check_track_needs_write();
        }
        let speed = self.speed(now);
        if self.spinning || speed > LEAST_SPEED {
            // (Rounds halves away from zero.)
            self.timer = now + ((next_time - this_time) as f64 / speed).round() as i64;
        }
    }

    pub fn quasi_random_pulses(now: i64) -> u32 {
        let t = now as u32;
        ibm::fm_to_2us_pulses(0xFF, (t ^ t >> 8 ^ t >> 16 ^ t >> 24) as u8)
    }

    pub fn select_side(&mut self, upper: bool) {
        self.check_track_needs_write();
        if upper != self.is_side_upper {
            let fraction = self.position_fraction();
            self.is_side_upper = upper;
            self.set_position_fraction(fraction);
        }
    }

    pub fn write_pulses(&mut self, mut pulses: u32) {
        // Drives have their own write-protect failsafe.
        if self.write_protected() {
            return;
        }
        let Some(disc) = &mut self.disc else { return };
        if self.in_32us_mode {
            let existing = disc.read_pulses(self.is_side_upper, self.track, self.head_position);
            pulses = if self.pulse_position == 0 {
                existing & 0x0000_FFFF | pulses << 16
            } else {
                existing & 0xFFFF_0000 | pulses & 0xFFFF
            };
        }
        disc.write_pulses(self.is_side_upper, self.track, self.head_position, pulses);
    }

    pub fn set_32us_mode(&mut self, double_density: bool) {
        self.in_32us_mode = double_density;
    }

    /// Steps the head one of the controller's tracks; `delta` is 1 or -1.
    pub fn seek_one_track(&mut self, delta: i64) {
        let from = self.track;
        self.select_track(self.track as i64 + delta * self.tracks_per_step as i64);
        if self.track != from
            && let Some(steps) = &mut self.seek_steps
        {
            *steps += 1;
        }
    }

    /// The controller is about to seek `delta` of its tracks. Informational.
    pub fn notify_seek_amount(&mut self, delta: i64, step_ms: i64) {
        // None past either end of the surface; a last one onto the edge though it falls short.
        let (track, per_step) = (self.track as i64, self.tracks_per_step as i64);
        let last_track = ibm::TRACKS_PER_DISC as i64 - per_step;
        let target = (track + delta * per_step).max(0).min(last_track);
        let distance = (target - track).abs();
        let steps = delta.signum() * ((distance + per_step - 1) / per_step);
        self.seek_steps = (steps != 0).then_some(0);
        if steps != 0 {
            self.event(DriveEvent::SeekStart { steps, step_ms });
        }
    }

    pub fn notify_seek_end(&mut self) {
        if let Some(steps) = self.seek_steps.take() {
            self.event(DriveEvent::SeekEnd { steps });
        }
    }

    fn select_track(&mut self, new_track: i64) {
        self.check_track_needs_write();
        let fraction = self.position_fraction();
        self.track = new_track.clamp(0, (ibm::TRACKS_PER_DISC - self.tracks_per_step) as i64) as usize;
        self.set_position_fraction(fraction);
    }

    fn check_track_needs_write(&mut self) {
        let Some(disc) = &mut self.disc else { return };
        let Some((upper, track)) = disc.flush_writes() else { return };
        // A 48tpi head writes most of its band but not as far as the next 96tpi track, which is left blank in the guard
        // band.
        if self.tracks_per_step == 2 {
            disc.erase_track(upper, track ^ 1);
        }
    }
}
