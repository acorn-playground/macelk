//! WD1770/WD1772 floppy disc controller, with the drive control latch of the boards that carry it on the BBC.
//!
//! A port of jsbeeb's wd-fdc.js (Matt Godbolt et al., GPLv3), itself translated from beebjit by Chris Evans
//! (https://github.com/scarybeasts/beebjit).
//!
//! jsbeeb runs this from a scheduler of timed callbacks. Here `tick` runs once per microsecond and fires whatever has
//! come due: each drive's rotation step (an FM byte every 64us, or an MFM byte every 32us; see DiscDrive), and the
//! controller's one timer (step, settle, the 32us before a command completes). With nothing due, a tick is an increment
//! and a compare.

use serde::{Deserialize, Serialize};

use super::disc::ibm;
use super::disc_drive::{DiscDrive, DriveState};
use crate::state::raw_enum::raw_enum;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FDCVariant {
    WD1770,
    /// Faster step rates (the Master Compact's).
    WD1772,
}

/// How a board's drive control latch drives the controller's lines. Both latches are write only (reads see the stale data
/// bus).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlLayout {
    /// The Acorn 1770 board for the Model B: latch at &FE80, controller at &FE84. Bit 0 selects drive 0, 1 drive 1, 2 the
    /// upper side; 3 is single density, 5 clear holds the controller in reset.
    Acorn1770,
    /// The Master 128: latch at &FE24, controller at &FE28. Bit 0 selects drive 0, 1 drive 1; 2 clear holds the
    /// controller in reset; 4 selects the upper side, 5 is single density. (BeebEm takes bit 3 for drive 2, which isn't
    /// wired here.)
    Master128,
    /// Watford DDB2: bit 0 single density, 1 the upper side, 2 drive 1 (else drive 0); never in reset. Readable.
    WatfordDDB2,
    /// Watford DDB3: as the Acorn board, but readable.
    WatfordDDB3,
    /// Opus (latch at &FE84, controller at &FE80): bit 0 drive 1 (else 0), 1 the upper side, 6 double density; never in
    /// reset. Readable.
    Opus,
}

impl ControlLayout {
    /// Whether reading the latch gives it back (others give the stale bus).
    pub fn is_readable(self) -> bool {
        !matches!(self, ControlLayout::Acorn1770 | ControlLayout::Master128)
    }
}

/// The controller's lines, in the Acorn board's layout.
mod control {
    pub const NOT_RESET: u8 = 0x20;
    pub const SINGLE_DENSITY: u8 = 0x08;
    pub const SIDE: u8 = 0x04;
    pub const DRIVE1: u8 = 0x02;
    pub const DRIVE0: u8 = 0x01;
}

pub mod status {
    pub const MOTOR_ON: u8 = 0x80;
    pub const WRITE_PROTECTED: u8 = 0x40;
    pub const TYPE_I_SPIN_UP_DONE: u8 = 0x20;
    pub const DELETED_MARK: u8 = 0x20;
    pub const RECORD_NOT_FOUND: u8 = 0x10;
    pub const CRC_ERROR: u8 = 0x08;
    pub const TYPE_I_TRACK0: u8 = 0x04;
    pub const LOST_BYTE: u8 = 0x04;
    pub const TYPE_I_INDEX: u8 = 0x02;
    pub const DRQ: u8 = 0x02;
    pub const BUSY: u8 = 0x01;

    /// The type I bits that follow the drive's lines. Write protect is polled like track 0 after a type I command (Jean
    /// Louis-Guerin's WD1772 specification, status register summary, note 4).
    pub(super) const TYPE_I_POLLED: u8 = TYPE_I_TRACK0 | TYPE_I_INDEX | WRITE_PROTECTED;
}

mod command {
    pub const RESTORE: u8 = 0x00;
    pub const SEEK: u8 = 0x10;
    pub const STEP_NO_UPDATE: u8 = 0x20;
    pub const STEP_WITH_UPDATE: u8 = 0x30;
    pub const STEP_IN_NO_UPDATE: u8 = 0x40;
    pub const STEP_IN_WITH_UPDATE: u8 = 0x50;
    pub const STEP_OUT_NO_UPDATE: u8 = 0x60;
    pub const STEP_OUT_WITH_UPDATE: u8 = 0x70;
    pub const READ_SECTOR: u8 = 0x80;
    pub const WRITE_SECTOR: u8 = 0xA0;
    pub const WRITE_SECTOR_MULTI: u8 = 0xB0;
    pub const READ_ADDRESS: u8 = 0xC0;
    pub const FORCE_INTERRUPT: u8 = 0xD0;
    pub const READ_TRACK: u8 = 0xE0;
    pub const WRITE_TRACK: u8 = 0xF0;
}

mod command_bits {
    pub const TYPE_II_MULTI: u8 = 0x10;
    pub const DISABLE_SPIN_UP: u8 = 0x08;
    pub const TYPE_I_VERIFY: u8 = 0x04;
    pub const TYPE_II_OR_III_SETTLE: u8 = 0x04;
    pub const TYPE_II_DELETED: u8 = 0x01;
}

mod force_interrupt_bits {
    pub const INDEX_PULSE: u8 = 0x04;
    pub const IMMEDIATE: u8 = 0x08;
}

const FM_INDEX_MARK: u8 = 0xFC;

/// The datasheet figures. In jsbeeb #1225, 30ms reproduces the sectors a real Master 128 misses, and 15ms doesn't.
const WD1770_HEAD_SETTLE_MS: i64 = 30;
const WD1772_HEAD_SETTLE_MS: i64 = 15;

const DONE_DELAY_US: i64 = 32;

raw_enum! {
    enum Phase: u8 {
        Idle = 0,
        TimerWait = 1,
        SpinUpWait = 2,
        WaitIndex = 3,
        SearchID = 4,
        InID = 5,
        SearchData = 6,
        InData = 7,
        InReadTrack = 8,
        WriteSectorDelay = 9,
        WriteSectorLeadInFM = 10,
        WriteSectorLeadInMFM = 11,
        WriteSectorMarkerFM = 12,
        WriteSectorMarkerMFM = 13,
        WriteSectorBody = 14,
        WriteTrackSetup = 15,
        InWriteTrack = 16,
        CheckMulti = 17,
        Done = 18,
    }
}

raw_enum! {
    enum TimerState: u8 { None = 0, Settle = 1, Seek = 2, Done = 3, VerifySettle = 4 }
}

/// Everything about the controller and its drives (and their discs; see `DiscDrive::restore`), mid-command or not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WD1770State {
    variant: FDCVariant,
    drives: Vec<DriveState>,
    intrq: bool,
    drq: bool,
    /// Microseconds since power on.
    time: i64,
    timer_at: i64,
    /// The latch, in the Acorn board's layout. It picks the drive.
    control: u8,
    /// The latch as last written, for the boards that can read it back. (Older save states don't have it.)
    latch: Option<u8>,
    status_register: u8,
    track_register: u8,
    sector_register: u8,
    data_register: u8,
    do_raise_int_rq: bool,
    is_index_pulse: bool,
    is_interrupt_on_index_pulse: bool,
    #[serde(rename = "isWriteTrackCRCSecondByte")]
    is_write_track_crc_second_byte: bool,
    command: u8,
    command_type: i64,
    is_command_settle: bool,
    is_command_write: bool,
    is_command_verify: bool,
    is_command_multi: bool,
    is_command_deleted: bool,
    command_step_rate_ms: i64,
    /// For STEP, which goes the way the last step went.
    last_step_direction: i64,
    phase: Phase,
    timer_state: TimerState,
    state_count: i64,
    index_pulse_count: i64,
    mark_detector: u64,
    data_shifter: u32,
    data_shift_count: i64,
    deliver_data: u8,
    deliver_is_marker: bool,
    crc: u16,
    on_disc_track: u8,
    on_disc_sector: u8,
    on_disc_length: i64,
    #[serde(rename = "onDiscCRC")]
    on_disc_crc: u16,
    #[serde(rename = "lastMFMBit")]
    last_mfm_bit: bool,
}

impl WD1770State {
    pub fn variant(&self) -> FDCVariant {
        self.variant
    }

    /// Whether it's a controller of this variant's, with its two drives.
    pub fn is_for(&self, variant: FDCVariant) -> bool {
        self.variant == variant && self.drives.len() == 2
    }
}

pub struct WD1770 {
    pub drives: [DiscDrive; 2],
    /// The controller's own state, as it's saved. (The drives' own is theirs: here, `drives` is empty.)
    s: WD1770State,
    /// Both boards drive the 6502's NMI from DRQ or INTRQ.
    nmi: bool,
    next_event: i64,
}

impl WD1770 {
    pub fn new(variant: FDCVariant) -> Self {
        let mut fdc = WD1770 {
            drives: Default::default(),
            s: WD1770State {
                variant,
                drives: Vec::new(),
                intrq: false,
                drq: false,
                time: 0,
                timer_at: i64::MAX,
                control: 0,
                latch: Some(0),
                status_register: 0,
                track_register: 0,
                sector_register: 0,
                data_register: 0,
                do_raise_int_rq: false,
                is_index_pulse: false,
                is_interrupt_on_index_pulse: false,
                is_write_track_crc_second_byte: false,
                command: 0,
                command_type: 0,
                is_command_settle: false,
                is_command_write: false,
                is_command_verify: false,
                is_command_multi: false,
                is_command_deleted: false,
                command_step_rate_ms: 0,
                last_step_direction: 1,
                phase: Phase::Idle,
                timer_state: TimerState::None,
                state_count: 0,
                index_pulse_count: 0,
                mark_detector: 0,
                data_shifter: 0,
                data_shift_count: 0,
                deliver_data: 0,
                deliver_is_marker: false,
                crc: 0,
                on_disc_track: 0,
                on_disc_sector: 0,
                on_disc_length: 0,
                on_disc_crc: 0,
                last_mfm_bit: false,
            },
            nmi: false,
            next_event: i64::MAX,
        };
        fdc.power_on_reset();
        fdc
    }

    pub fn variant(&self) -> FDCVariant {
        self.s.variant
    }

    /// The interrupt request output: a command has finished.
    #[inline]
    pub fn intrq(&self) -> bool {
        self.s.intrq
    }

    /// The data request output: the data register wants reading or writing.
    #[inline]
    pub fn drq(&self) -> bool {
        self.s.drq
    }

    /// DRQ or INTRQ, which both boards drive the 6502's NMI from.
    #[inline]
    pub fn nmi(&self) -> bool {
        self.nmi
    }

    /// Microseconds since power on.
    pub fn time(&self) -> i64 {
        self.s.time
    }

    // Clock

    /// Advances 1us.
    #[inline(always)]
    pub fn tick(&mut self) {
        self.s.time += 1;
        if self.s.time >= self.next_event {
            self.run_due_events();
        }
    }

    #[inline(never)]
    fn run_due_events(&mut self) {
        loop {
            if self.s.timer_at <= self.s.time {
                self.s.timer_at = i64::MAX;
                self.timer_fired();
            } else if self.drives[0].timer <= self.s.time {
                self.rotate(0);
            } else if self.drives[1].timer <= self.s.time {
                self.rotate(1);
            } else {
                break;
            }
        }
        self.update_next_event();
    }

    fn update_next_event(&mut self) {
        self.next_event = self.s.timer_at.min(self.drives[0].timer).min(self.drives[1].timer);
    }

    fn rotate(&mut self, drive: usize) {
        let read = self.drives[drive].rotation_pulses(self.s.time);
        if let Some((pulses, count)) = read
            && self.selected_drive() == Some(drive)
            && self.s.status_register & status::MOTOR_ON != 0
        {
            self.pulses_received(pulses, count);
        }
        self.drives[drive].advance_rotation(self.s.time);
    }

    // Reset

    /// The reset line: spins down, clears status and interrupts, and holds the sector register at 1 (track and data are
    /// left alone).
    pub fn reset(&mut self) {
        self.set_control(0);
        self.update_next_event();
    }

    pub fn power_on_reset(&mut self) {
        self.reset();
        // The reset line doesn't seem to affect the track or data registers.
        self.s.track_register = 0;
        self.s.data_register = 0;
    }

    // Registers

    /// Reads a register: 0 status, 1 track, 2 sector, 3 data.
    pub fn read(&mut self, register: u16) -> u8 {
        let value = self.peek(register);
        match register & 3 {
            // Reading status clears INTRQ.
            0 => self.set_int_rq(false),
            3 if self.s.command_type == 2 || self.s.command_type == 3 => self.set_drq(false),
            _ => {}
        }
        value
    }

    /// What `read` would return, without clearing INTRQ or DRQ.
    pub fn peek(&self, register: u16) -> u8 {
        match register & 3 {
            0 => self.s.status_register,
            1 => self.s.track_register,
            2 => self.s.sector_register,
            _ => self.s.data_register,
        }
    }

    /// Writes a register: 0 command, 1 track, 2 sector, 3 data.
    pub fn write(&mut self, register: u16, value: u8) {
        match register & 3 {
            0 => {
                // Commands are ignored in reset.
                if !self.is_reset() {
                    self.do_command(value);
                }
            }
            1 => self.s.track_register = value,
            2 => {
                // As is the sector register (though not track and data).
                if !self.is_reset() {
                    self.s.sector_register = value;
                }
            }
            _ => {
                if self.s.command_type == 2 || self.s.command_type == 3 {
                    self.set_drq(false);
                }
                self.s.data_register = value;
            }
        }
        self.update_next_event();
    }

    /// Writes the board's drive control latch.
    pub fn write_control(&mut self, value: u8, layout: ControlLayout) {
        self.s.latch = Some(value);
        self.set_control(Self::control_lines(value, layout));
        self.update_next_event();
    }

    fn control_lines(value: u8, layout: ControlLayout) -> u8 {
        use control::*;
        let line = |bit: u8, line: u8| if value & bit != 0 { line } else { 0 };
        match layout {
            ControlLayout::Acorn1770 | ControlLayout::WatfordDDB3 => {
                value & (NOT_RESET | SINGLE_DENSITY | SIDE | DRIVE1 | DRIVE0)
            }
            ControlLayout::Master128 => {
                line(0x04, NOT_RESET)
                    | line(0x01, DRIVE0)
                    | line(0x02, DRIVE1)
                    | line(0x10, SIDE)
                    | line(0x20, SINGLE_DENSITY)
            }
            ControlLayout::WatfordDDB2 => {
                let drive = if value & 0x04 != 0 { DRIVE1 } else { DRIVE0 };
                NOT_RESET | drive | line(0x01, SINGLE_DENSITY) | line(0x02, SIDE)
            }
            ControlLayout::Opus => {
                let drive = if value & 0x01 != 0 { DRIVE1 } else { DRIVE0 };
                NOT_RESET | drive | (line(0x40, SINGLE_DENSITY) ^ SINGLE_DENSITY) | line(0x02, SIDE)
            }
        }
    }

    /// The latch as last written, for the boards that can read it back.
    pub fn latch(&self) -> u8 {
        self.s.latch.unwrap_or(0)
    }

    fn drive_for(control: u8) -> Option<usize> {
        match control & (control::DRIVE0 | control::DRIVE1) {
            0 => None,
            control::DRIVE1 => Some(1),
            _ => Some(0),
        }
    }

    /// The selected drive (drive 0 if the latch selects both), if any.
    #[inline]
    pub fn selected_drive(&self) -> Option<usize> {
        Self::drive_for(self.s.control)
    }

    fn drive(&self) -> Option<&DiscDrive> {
        self.selected_drive().map(|d| &self.drives[d])
    }

    fn drive_mut(&mut self) -> Option<&mut DiscDrive> {
        self.selected_drive().map(|d| &mut self.drives[d])
    }

    pub fn is_double_density(&self) -> bool {
        self.s.control & control::SINGLE_DENSITY == 0
    }
    pub fn is_side_upper(&self) -> bool {
        self.s.control & control::SIDE != 0
    }
    pub fn is_reset(&self) -> bool {
        self.s.control & control::NOT_RESET == 0
    }

    /// Each drive's activity light: its select line, gated by the motor.
    pub fn drive_light(&self, drive: usize) -> bool {
        self.drives[drive].spinning() && self.selected_drive() == Some(drive)
    }

    // Interrupts

    fn update_nmi(&mut self) {
        self.nmi = self.s.drq || self.s.intrq;
    }

    fn set_int_rq(&mut self, level: bool) {
        self.s.intrq = level;
        self.update_nmi();
    }

    fn set_drq(&mut self, level: bool) {
        self.s.drq = level;
        if level {
            if self.s.status_register & status::DRQ != 0 {
                self.s.status_register |= status::LOST_BYTE;
            }
            self.s.status_register |= status::DRQ;
        } else {
            self.s.status_register &= !status::DRQ;
        }
        self.update_nmi();
    }

    // Commands

    fn do_command(&mut self, value: u8) {
        let command = value & 0xF0;
        if command == command::FORCE_INTERRUPT {
            self.handle_force_interrupt(value);
            return;
        }
        // Whether a command does anything when busy seems to depend on the current command, the new one and where the
        // state machine is. jsbeeb ignores it.
        if self.s.status_register & status::BUSY != 0 {
            return;
        }

        self.s.command = command;
        self.s.is_command_settle = false;
        self.s.is_command_write = false;
        self.s.is_command_verify = false;
        self.s.is_command_multi = false;
        self.s.is_command_deleted = false;
        self.s.is_interrupt_on_index_pulse = false;
        self.s.is_write_track_crc_second_byte = false;

        match command {
            command::RESTORE..=command::STEP_OUT_WITH_UPDATE => {
                self.s.command_type = 1;
                self.s.is_command_verify = value & command_bits::TYPE_I_VERIFY != 0;
                self.s.command_step_rate_ms = self.step_rate_ms(value);
            }
            command::READ_SECTOR..=command::WRITE_SECTOR_MULTI => {
                self.s.command_type = 2;
                self.s.is_command_multi = value & command_bits::TYPE_II_MULTI != 0;
            }
            // Read address, read track, write track.
            _ => self.s.command_type = 3,
        }
        if self.s.command_type != 1 && value & command_bits::TYPE_II_OR_III_SETTLE != 0 {
            self.s.is_command_settle = true;
        }
        if matches!(command, command::WRITE_SECTOR | command::WRITE_SECTOR_MULTI | command::WRITE_TRACK) {
            self.s.is_command_write = true;
            self.s.is_command_deleted = value & command_bits::TYPE_II_DELETED != 0;
        }
        // All but force interrupt clear INTRQ, DRQ and the result bits, set busy, and spin up if need be and not
        // inhibited.
        self.set_drq(false);
        self.set_int_rq(false);
        self.s.status_register = self.s.status_register & status::MOTOR_ON | status::BUSY;

        self.s.index_pulse_count = 0;
        if self.s.status_register & status::MOTOR_ON != 0 {
            self.settle_then_dispatch();
        } else {
            self.set_motor(true);
            // A strange facility: sensible for a seek, as the head can get moving while the motor spins up, but other
            // commands start at once too.
            if value & command_bits::DISABLE_SPIN_UP != 0 {
                self.s.index_pulse_count = 6;
                self.settle_then_dispatch();
            } else {
                self.set_state(Phase::SpinUpWait);
            }
        }
    }

    fn step_rate_ms(&self, value: u8) -> i64 {
        let is_1772 = self.s.variant == FDCVariant::WD1772;
        match value & 0x03 {
            0 => 6,
            1 => 12,
            2 if is_1772 => 2,
            2 => 20,
            _ if is_1772 => 3,
            _ => 30,
        }
    }

    fn head_settle_us(&self) -> i64 {
        1000 * match self.s.variant {
            FDCVariant::WD1770 => WD1770_HEAD_SETTLE_MS,
            FDCVariant::WD1772 => WD1772_HEAD_SETTLE_MS,
        }
    }

    fn handle_force_interrupt(&mut self, value: u8) {
        // From testing on a real 1772 (beebjit):
        // - The command is aborted at once in all cases.
        // - The completion INTRQ is inhibited for &D0 (Watford DDFS cares).
        // - If the motor is off, it spins up and goes idle, a little like a type I command: the index pulse shows in the
        //   status register.
        // - Interrupt on index pulse is only for the current command.
        if self.s.status_register & status::BUSY != 0 {
            // Any pending timer belongs to the command being aborted.
            self.clear_timer();
            self.command_done(false);
        } else {
            self.s.index_pulse_count = 0;
            self.s.command_type = 1;
            self.s.status_register &= status::MOTOR_ON;
            self.set_motor(true);
        }
        if value & force_interrupt_bits::IMMEDIATE != 0 {
            self.set_int_rq(true);
        }
        self.s.is_interrupt_on_index_pulse = value & force_interrupt_bits::INDEX_PULSE != 0;
        // The other two bits interrupt on the ready line's transitions. The BBC ties READY active, so neither can happen.
    }

    fn timer_fired(&mut self) {
        if self.s.status_register & status::BUSY == 0 {
            return;
        }
        match std::mem::replace(&mut self.s.timer_state, TimerState::None) {
            TimerState::Settle => self.dispatch_command(),
            TimerState::Seek => {
                if (command::STEP_NO_UPDATE..=command::STEP_OUT_WITH_UPDATE).contains(&self.s.command) {
                    self.check_verify();
                } else {
                    self.do_seek_step_or_verify();
                }
            }
            TimerState::Done => self.done_timer(),
            TimerState::VerifySettle => {
                self.s.index_pulse_count = 0;
                self.set_state(Phase::SearchID);
            }
            TimerState::None => {}
        }
    }

    fn set_control(&mut self, value: u8) {
        if self.selected_drive() != Self::drive_for(value)
            && let Some(drive) = self.drive_mut()
        {
            drive.notify_seek_end();
        }
        self.s.control = value;
        if let Some(drive) = self.drive_mut() {
            drive.select_side(value & control::SIDE != 0);
        }
        for drive in &mut self.drives {
            drive.set_32us_mode(value & control::SINGLE_DENSITY == 0);
        }

        if !self.is_reset() {
            return;
        }
        self.clear_state();
        self.set_motor(false);
        self.s.status_register = 0;
        // On a real machine, reset seems to hold the sector register at 1 but leave track and data alone (and let them
        // change).
        self.s.sector_register = 1;
        self.s.intrq = false;
        self.s.drq = false;
        self.update_nmi();
        self.s.mark_detector = 0;
        self.s.data_shifter = 0;
        self.s.data_shift_count = 0;
        self.s.is_index_pulse = false;
        self.s.last_mfm_bit = false;
        self.s.deliver_data = 0;
        self.s.deliver_is_marker = false;
    }

    /// MO is one line on the drive cable, so every drive turns while it's on.
    fn set_motor(&mut self, on: bool) {
        if on {
            self.s.status_register |= status::MOTOR_ON;
        } else {
            self.s.status_register &= !status::MOTOR_ON;
        }
        for drive in &mut self.drives {
            if on {
                drive.start_spinning(self.s.time);
            } else {
                drive.stop_spinning(self.s.time);
            }
        }
    }

    fn make_seek_noise(&mut self, delta: i64) {
        let step_ms = self.s.command_step_rate_ms;
        if let Some(drive) = self.drive_mut() {
            drive.notify_seek_amount(delta, step_ms);
        }
    }

    fn dispatch_command(&mut self) {
        if self.s.is_command_write && self.drive().is_some_and(DiscDrive::write_protected) {
            self.s.status_register |= status::WRITE_PROTECTED;
            self.command_done(true);
            return;
        }

        match self.s.command {
            command::RESTORE => {
                self.s.track_register = 0xFF;
                self.s.data_register = 0;
                // The head steps out from wherever it is, whatever the track register says.
                if let Some(drive) = self.drive() {
                    self.make_seek_noise(-(drive.logical_track() as i64));
                }
                self.do_seek_step_or_verify();
            }
            command::SEEK => {
                self.make_seek_noise(self.s.data_register as i64 - self.s.track_register as i64);
                self.do_seek_step_or_verify();
            }
            command::STEP_NO_UPDATE | command::STEP_WITH_UPDATE => {
                self.make_seek_noise(self.s.last_step_direction);
                self.do_seek_step(self.s.last_step_direction, self.s.command == command::STEP_WITH_UPDATE);
            }
            command::STEP_IN_NO_UPDATE | command::STEP_IN_WITH_UPDATE => {
                self.make_seek_noise(1);
                self.do_seek_step(1, self.s.command == command::STEP_IN_WITH_UPDATE);
            }
            command::STEP_OUT_NO_UPDATE | command::STEP_OUT_WITH_UPDATE => {
                self.make_seek_noise(-1);
                self.do_seek_step(-1, self.s.command == command::STEP_OUT_WITH_UPDATE);
            }
            command => {
                self.set_state(match command {
                    command::READ_TRACK => Phase::WaitIndex,
                    command::WRITE_TRACK => Phase::WriteTrackSetup,
                    // Read and write sector, read address.
                    _ => Phase::SearchID,
                });
                self.s.index_pulse_count = 0;
            }
        }
    }

    // Bit processor

    fn pulses_received(&mut self, pulses: u32, count: u32) {
        let was_index_pulse = self.s.is_index_pulse;
        self.s.is_index_pulse = self.drive().is_some_and(DiscDrive::index_pulse);
        let is_index_edge = self.s.is_index_pulse && !was_index_pulse;
        let is_mfm = count == 16;

        if self.s.is_interrupt_on_index_pulse && is_index_edge {
            self.set_int_rq(true);
        }

        // Idle after a type I command, the index pulse and track 0 bits stay maintained, until spin-down.
        self.update_type_i_status_bits();

        match self.s.phase {
            Phase::Idle => self.pulses_idle(),
            Phase::TimerWait => {}
            Phase::SpinUpWait => {
                if self.s.index_pulse_count >= 6 {
                    if self.s.command_type == 1 {
                        self.s.status_register |= status::TYPE_I_SPIN_UP_DONE;
                    }
                    self.settle_then_dispatch();
                }
            }
            Phase::WaitIndex => {
                if is_index_edge {
                    self.set_state(Phase::InReadTrack);
                    // This byte, right after the index pulse, is part of the track (confirmed with a real 1772 and
                    // Gotek).
                    self.bitstream_received(pulses, count, false);
                }
            }
            Phase::SearchID | Phase::InID | Phase::SearchData | Phase::InData | Phase::InReadTrack => {
                self.bitstream_received(pulses, count, is_index_edge);
                if self.s.index_pulse_count >= 6 {
                    self.s.status_register |= status::RECORD_NOT_FOUND;
                    self.command_done(true);
                }
            }
            Phase::WriteSectorDelay => self.pulses_sector_delay(is_mfm),
            Phase::WriteSectorLeadInFM => {
                self.write_byte(is_mfm, 0x00, false);
                self.s.state_count += 1;
                if self.s.state_count == 6 {
                    self.set_state(Phase::WriteSectorMarkerFM);
                }
            }
            Phase::WriteSectorLeadInMFM => {
                if self.s.state_count >= 11 {
                    self.write_byte(is_mfm, 0x00, false);
                }
                self.s.state_count += 1;
                if self.s.state_count == 23 {
                    self.set_state(Phase::WriteSectorMarkerMFM);
                }
            }
            Phase::WriteSectorMarkerFM => {
                let mark = self.data_mark();
                self.s.crc = ibm::crc_add(ibm::crc_init(false), mark);
                self.write_byte(false, mark, true);
                self.set_state(Phase::WriteSectorBody);
            }
            Phase::WriteSectorMarkerMFM => {
                if self.s.state_count < 3 {
                    self.write_byte(true, 0xA1, true);
                }
                self.s.state_count += 1;
                if self.s.state_count == 4 {
                    let mark = self.data_mark();
                    self.s.crc = ibm::crc_add(ibm::crc_init(true), mark);
                    self.write_byte(true, mark, false);
                    self.set_state(Phase::WriteSectorBody);
                }
            }
            Phase::WriteSectorBody => self.pulses_write_sector_body(is_mfm),
            Phase::CheckMulti => {
                if self.s.is_command_multi {
                    self.s.sector_register = self.s.sector_register.wrapping_add(1);
                    self.s.index_pulse_count = 0;
                    self.set_state(Phase::SearchID);
                } else {
                    self.command_done(true);
                }
            }
            Phase::WriteTrackSetup => self.pulses_write_track_setup(),
            Phase::InWriteTrack => self.pulses_in_write_track(is_mfm, is_index_edge),
            Phase::Done => self.command_done(true),
        }

        if is_index_edge {
            self.s.index_pulse_count += 1;
        }
    }

    fn data_mark(&self) -> u8 {
        if self.s.is_command_deleted { ibm::DELETED_DATA_MARK_DATA_PATTERN } else { ibm::DATA_MARK_DATA_PATTERN }
    }

    fn pulses_idle(&mut self) {
        // Sources disagree on 9 or 10 index pulses to spin down.
        if self.s.index_pulse_count < 9 {
            return;
        }
        self.set_motor(false);
        // In scarybeasts' testing on a 1772 the polled track 0 and index bits clear on spin down; write protect is
        // assumed to go too.
        if self.s.command_type == 1 {
            self.s.status_register &= !status::TYPE_I_POLLED;
        }
    }

    fn settle_then_dispatch(&mut self) {
        if self.s.is_command_settle {
            self.start_timer(TimerState::Settle, self.head_settle_us());
        } else {
            self.dispatch_command();
        }
    }

    fn pulses_sector_delay(&mut self, is_mfm: bool) {
        // Byte for byte as the datasheet.
        if self.s.state_count == 0 {
            self.s.index_pulse_count = 0;
        } else if self.s.state_count == 1 {
            self.set_drq(true);
        } else if self.s.state_count == 10 && self.s.status_register & status::DRQ != 0 {
            self.s.status_register |= status::LOST_BYTE;
            self.command_done(true);
        }
        self.s.state_count += 1;
        if self.s.state_count == 12 {
            self.set_state(if is_mfm { Phase::WriteSectorLeadInMFM } else { Phase::WriteSectorLeadInFM });
        }
    }

    /// The byte the host has given for writing: 0, and a lost byte, if it hasn't.
    fn byte_from_host(&mut self) -> u8 {
        if self.s.status_register & status::DRQ != 0 {
            self.s.status_register |= status::LOST_BYTE;
            0
        } else {
            self.s.data_register
        }
    }

    fn pulses_write_sector_body(&mut self, is_mfm: bool) {
        if self.s.state_count < self.s.on_disc_length {
            let byte = self.byte_from_host();
            self.s.crc = ibm::crc_add(self.s.crc, byte);
            self.write_byte(is_mfm, byte, false);
            if self.s.state_count != self.s.on_disc_length - 1 {
                self.set_drq(true);
            }
        } else if self.s.state_count < self.s.on_disc_length + 2 {
            self.write_byte(is_mfm, (self.s.crc >> 8) as u8, false);
            self.s.crc <<= 8;
        } else {
            self.write_byte(is_mfm, 0xFF, false);
            self.set_state(Phase::CheckMulti);
        }
        self.s.state_count += 1;
    }

    fn pulses_write_track_setup(&mut self) {
        if self.s.state_count == 0 {
            self.s.index_pulse_count = 0;
            self.set_drq(true);
        } else if self.s.state_count == 3 {
            if self.s.status_register & status::DRQ != 0 {
                self.s.status_register |= status::LOST_BYTE;
                self.command_done(true);
            } else {
                self.set_state(Phase::InWriteTrack);
                return;
            }
        }
        self.s.state_count += 1;
    }

    fn pulses_in_write_track(&mut self, is_mfm: bool, is_index_edge: bool) {
        if self.s.state_count == 0 && !is_index_edge {
            return;
        }
        if self.s.state_count > 0 && is_index_edge {
            self.command_done(true);
            return;
        }
        if self.s.is_write_track_crc_second_byte {
            self.write_byte(is_mfm, self.s.crc as u8, false);
            self.s.is_write_track_crc_second_byte = false;
            self.set_drq(true);
            return;
        }
        let mut byte = self.byte_from_host();
        let mut is_marker = false;
        let mut is_preset_crc = false;
        match byte {
            0xF5 => {
                // Documented as not allowed in FM, where it writes 0xA1 as in MFM; whether clocks go missing or the CRC
                // presets isn't known. jsbeeb rejects it; here FM gets a plain 0xA1 with a preset CRC.
                is_marker = is_mfm;
                is_preset_crc = true;
                byte = 0xA1;
            }
            0xF6 => {
                is_marker = is_mfm;
                byte = 0xC2;
            }
            0xF8..=0xFB | 0xFE if !is_mfm => {
                is_marker = true;
                is_preset_crc = true;
            }
            FM_INDEX_MARK if !is_mfm => is_marker = true,
            _ => {}
        }
        if is_preset_crc {
            self.s.crc = ibm::crc_init(is_mfm);
        }
        if byte == 0xF7 {
            self.write_byte(is_mfm, (self.s.crc >> 8) as u8, false);
            self.s.is_write_track_crc_second_byte = true;
        } else {
            self.write_byte(is_mfm, byte, is_marker);
            if !(is_mfm && is_preset_crc) {
                self.s.crc = ibm::crc_add(self.s.crc, byte);
            }
            self.set_drq(true);
        }
        self.s.state_count += 1;
    }

    fn mark_detector_triggered(&mut self) -> bool {
        let detector = self.s.mark_detector;
        if self.is_double_density() {
            // Unsure exactly when MFM syncs are spotted. Here it's MFM 0x00 then a sync, 0xA1 or 0xC2. The documented
            // sequences are 12x 0x00 then 3x 0xA1 (sync) or 3x 0xC2 (index).
            let last_word = detector as u32;
            if last_word == 0xAAAA_4489 {
                self.s.deliver_data = 0xA1;
                return true;
            }
            // Ordinary data can encode this too (01 FE 29 does), so it only resyncs where the spec says it may, in read
            // track.
            if last_word == 0xAAAA_5224 && self.s.phase == Phase::InReadTrack {
                self.s.deliver_data = 0xC2;
                return true;
            }
            // The byte after 3 syncs is a marker. After 3 index syncs it's the index mark, which opens no field, so stays
            // untagged.
            if detector & 0xFFFF_FFFF_FFFF_0000 == 0x4489_4489_4489_0000 {
                self.s.deliver_is_marker = true;
            }
            return false;
        }
        // The FM mark detector seems to need 4 data bits' worth of zeros, with clock bits set, to trigger (scarybeasts'
        // real 1772).
        if detector & 0x0000_FFFF_0000_0000 != 0x0000_8888_0000_0000 {
            return false;
        }
        let fm = ibm::fm_from_2us_pulses(detector as u32);
        // A mark reads back with the clocks write track gives it.
        if fm.iffy || fm_marker_clocks(fm.data) != Some(fm.clocks) {
            return false;
        }
        self.s.deliver_data = fm.data;
        self.s.deliver_is_marker = fm.data != FM_INDEX_MARK;
        true
    }

    fn bit_received(&mut self, bit: u32) {
        // The mark detector always runs: read track resyncs mid-command.
        self.s.mark_detector = self.s.mark_detector << 1 | bit as u64;
        if self.mark_detector_triggered() {
            self.s.data_shifter = 0;
            self.s.data_shift_count = 0;
            return;
        }
        self.s.data_shifter = self.s.data_shifter << 1 | bit;
        self.s.data_shift_count += 1;
        if self.is_double_density() {
            if self.s.data_shift_count == 16 {
                self.s.deliver_data = ibm::mfm_from_2us_pulses(self.s.data_shifter);
                self.s.data_shifter = 0;
                self.s.data_shift_count = 0;
            }
        } else if self.s.data_shift_count == 32 {
            let fm = ibm::fm_from_2us_pulses(self.s.data_shifter);
            // MFM read as FM has pulses off the 4us grid: unstable bits.
            self.s.deliver_data = if !fm.iffy {
                fm.data
            } else if self.selected_drive().is_some() {
                ibm::fm_from_2us_pulses(DiscDrive::quasi_random_pulses(self.s.time)).data
            } else {
                0
            };
            self.s.data_shifter = 0;
            self.s.data_shift_count = 0;
        }
    }

    fn bitstream_received(&mut self, pulses: u32, count: u32, is_index_edge: bool) {
        for bit in (0..count).rev() {
            self.bit_received(pulses >> bit & 1);
        }
        self.byte_received(is_index_edge);
    }

    fn write_byte(&mut self, is_mfm: bool, byte: u8, is_marker: bool) {
        let pulses = match (is_mfm, is_marker) {
            (true, true) if byte == 0xC2 => ibm::MFM_C2_SYNC,
            (true, true) => ibm::MFM_A1_SYNC,
            (true, false) => {
                let (last_bit, pulses) = ibm::mfm_to_2us_pulses(self.s.last_mfm_bit, byte);
                self.s.last_mfm_bit = last_bit;
                pulses
            }
            (false, true) => ibm::fm_to_2us_pulses(fm_marker_clocks(byte).unwrap_or(0xFF), byte),
            (false, false) => ibm::fm_to_2us_pulses(0xFF, byte),
        };
        if let Some(drive) = self.drive_mut() {
            drive.write_pulses(pulses);
        }
    }

    fn update_type_i_status_bits(&mut self) {
        if self.s.command_type != 1 {
            return;
        }
        let mut bits = 0;
        if let Some(drive) = self.drive() {
            if drive.track() == 0 {
                bits |= status::TYPE_I_TRACK0;
            }
            if drive.index_pulse() {
                bits |= status::TYPE_I_INDEX;
            }
            if drive.write_protected() {
                bits |= status::WRITE_PROTECTED;
            }
        }
        self.s.status_register = self.s.status_register & !status::TYPE_I_POLLED | bits;
    }

    // Timer and completion

    fn set_state(&mut self, new_phase: Phase) {
        self.s.phase = new_phase;
        self.s.state_count = 0;
    }

    fn clear_timer(&mut self) {
        self.s.timer_state = TimerState::None;
        self.s.timer_at = i64::MAX;
    }

    fn clear_state(&mut self) {
        self.set_state(Phase::Idle);
        self.clear_timer();
        self.s.index_pulse_count = 0;
    }

    fn start_timer(&mut self, state: TimerState, us: i64) {
        self.s.timer_state = state;
        self.set_state(Phase::TimerWait);
        self.s.timer_at = self.s.time + us;
    }

    fn command_done(&mut self, raise_int_rq: bool) {
        self.s.do_raise_int_rq = raise_int_rq;
        self.start_timer(TimerState::Done, DONE_DELAY_US);
    }

    fn done_timer(&mut self) {
        self.s.status_register &= !status::BUSY;
        self.clear_state();
        self.update_type_i_status_bits();
        // DRQ is left as it is.
        if self.s.do_raise_int_rq {
            self.set_int_rq(true);
        }
    }

    fn notify_seek_end(&mut self) {
        if let Some(drive) = self.drive_mut() {
            drive.notify_seek_end();
        }
    }

    /// A restore that steps 255 times without finding track 0 stops there, with a seek error if it was to verify.
    fn give_up_restore(&mut self) {
        self.notify_seek_end();
        if self.s.is_command_verify {
            self.s.status_register |= status::RECORD_NOT_FOUND;
        }
        self.command_done(true);
    }

    fn check_verify(&mut self) {
        self.notify_seek_end();
        if self.s.is_command_verify {
            self.start_timer(TimerState::VerifySettle, self.head_settle_us());
        } else {
            self.command_done(true);
        }
    }

    fn do_seek_step(&mut self, direction: i64, update_track: bool) {
        self.s.last_step_direction = direction;
        if let Some(drive) = self.drive_mut() {
            drive.seek_one_track(direction);
        }
        if update_track {
            self.s.track_register = self.s.track_register.wrapping_add(direction as u8);
        }
        // TRK0 may have changed.
        self.update_type_i_status_bits();
        self.start_timer(TimerState::Seek, self.s.command_step_rate_ms * 1000);
    }

    fn do_seek_step_or_verify(&mut self) {
        let track = self.drive().map(DiscDrive::track);
        if self.s.track_register == self.s.data_register {
            if self.s.command == command::RESTORE && track != Some(0) {
                self.give_up_restore();
            } else {
                self.check_verify();
            }
            return;
        }
        let direction = if self.s.track_register > self.s.data_register { -1 } else { 1 };
        if track == Some(0) && direction == -1 {
            self.s.track_register = 0;
            self.check_verify();
            return;
        }
        self.do_seek_step(direction, true);
    }

    // Bytes read

    fn byte_received(&mut self, is_index_edge: bool) {
        let is_marker = std::mem::take(&mut self.s.deliver_is_marker);
        let byte = self.s.deliver_data;

        match self.s.phase {
            Phase::SearchID => {
                // The WD1772 takes the whole range of marks (Jean Louis-Guerin's WD1772 specification, "Type II
                // commands").
                if is_marker && is_id_mark(byte) {
                    self.set_state(Phase::InID);
                    self.s.crc = ibm::crc_add(ibm::crc_init(self.is_double_density()), byte);
                }
            }
            Phase::InID => self.byte_received_in_id(byte),
            Phase::SearchData => self.byte_received_search_data(byte, is_marker),
            Phase::InData => self.byte_received_in_data(byte),
            Phase::InReadTrack => {
                if is_index_edge {
                    self.command_done(true);
                } else {
                    self.send_data_to_host(byte);
                }
            }
            _ => {}
        }
    }

    fn byte_received_in_id(&mut self, byte: u8) {
        let is_read_address = self.s.command == command::READ_ADDRESS;
        match self.s.state_count {
            0 => {
                self.s.on_disc_track = byte;
                // "The Track Address of the ID field is written into the sector register."
                if is_read_address {
                    self.s.sector_register = byte;
                }
            }
            2 => self.s.on_disc_sector = byte,
            // Only the low two bits count (Jean Louis-Guerin's WD1772 specification).
            3 => self.s.on_disc_length = 128 << (byte & 0x03),
            _ => {}
        }
        // Unlike the 8271, the CRC bytes come too.
        if is_read_address {
            self.send_data_to_host(byte);
        }
        if self.s.state_count < 4 {
            self.s.crc = ibm::crc_add(self.s.crc, byte);
        } else {
            self.s.on_disc_crc = self.s.on_disc_crc << 8 | byte as u16;
        }
        self.s.state_count += 1;
        if self.s.state_count != 6 {
            return;
        }

        let is_crc_error = self.s.crc != self.s.on_disc_crc;
        if is_read_address {
            if is_crc_error {
                self.s.status_register |= status::CRC_ERROR;
            }
            // A single record, not synchronised to the index. The 1770 delivers the last byte's DRQ separately from
            // dropping busy.
            self.set_state(Phase::Done);
            return;
        }
        // No CRC error unless the fields match.
        if self.s.track_register != self.s.on_disc_track
            || self.s.command_type == 2 && self.s.sector_register != self.s.on_disc_sector
        {
            self.set_state(Phase::SearchID);
            return;
        }
        if is_crc_error {
            // Unlike the 8271, the 1770 keeps going.
            self.s.status_register |= status::CRC_ERROR;
            self.set_state(Phase::SearchID);
            return;
        }
        if self.s.command_type == 1 {
            self.command_done(true);
        } else if self.s.is_command_write {
            self.set_state(Phase::WriteSectorDelay);
        } else {
            self.set_state(Phase::SearchData);
        }
    }

    fn byte_received_search_data(&mut self, byte: u8, is_marker: bool) {
        self.s.state_count += 1;
        let multiplier = if self.is_double_density() { 2 } else { 1 };
        // As the 8271, the data mark is only seen after 14 bytes; unlike it, the 1770 gives up a while later.
        if self.s.state_count < 14 * multiplier {
            return;
        }
        if self.s.state_count > 31 * multiplier {
            self.set_state(Phase::SearchID);
            return;
        }
        if !is_marker || !(is_data_mark(byte) || is_deleted_data_mark(byte)) {
            return;
        }
        // On a real 1772 the deleted bit shows at once, and on a multi-sector read stays set once any deleted sector is
        // seen.
        if is_deleted_data_mark(byte) {
            self.s.status_register |= status::DELETED_MARK;
        }
        self.set_state(Phase::InData);
        // A header CRC error can be followed by a good matching header.
        self.s.status_register &= !status::CRC_ERROR;
        self.s.crc = ibm::crc_add(ibm::crc_init(self.is_double_density()), byte);
    }

    fn byte_received_in_data(&mut self, byte: u8) {
        self.s.state_count += 1;
        if self.s.state_count <= self.s.on_disc_length {
            self.s.crc = ibm::crc_add(self.s.crc, byte);
            self.send_data_to_host(byte);
            return;
        }
        if self.s.state_count <= self.s.on_disc_length + 2 {
            self.s.on_disc_crc = self.s.on_disc_crc << 8 | byte as u16;
            return;
        }
        if self.s.crc != self.s.on_disc_crc {
            // Terminal, even mid multi-sector read.
            self.s.status_register |= status::CRC_ERROR;
            self.command_done(true);
            return;
        }
        self.set_state(Phase::CheckMulti);
    }

    fn send_data_to_host(&mut self, byte: u8) {
        self.set_drq(true);
        self.s.data_register = byte;
    }

    // State

    pub fn state(&self) -> WD1770State {
        WD1770State { drives: self.drives.iter().map(DiscDrive::state).collect(), ..self.s.clone() }
    }

    /// Restores the controller and its drives. The state must be from the same variant (`WD1770State::is_for`): if it
    /// isn't, this does nothing and returns false.
    pub fn restore(&mut self, state: &WD1770State) -> bool {
        if !state.is_for(self.s.variant) {
            return false;
        }
        for (drive, saved) in self.drives.iter_mut().zip(&state.drives) {
            drive.restore(saved);
        }
        self.s = WD1770State { drives: Vec::new(), latch: Some(state.latch.unwrap_or(0)), ..state.clone() };
        self.update_nmi();
        self.update_next_event();
        true
    }
}

fn is_id_mark(byte: u8) -> bool {
    byte >= 0xFC
}
fn is_data_mark(byte: u8) -> bool {
    byte == 0xFA || byte == 0xFB
}
fn is_deleted_data_mark(byte: u8) -> bool {
    byte == 0xF8 || byte == 0xF9
}

fn fm_marker_clocks(byte: u8) -> Option<u8> {
    match byte {
        FM_INDEX_MARK => Some(0xD7),
        0xF8..=0xFB | 0xFE => Some(ibm::MARK_CLOCK_PATTERN),
        _ => None,
    }
}
