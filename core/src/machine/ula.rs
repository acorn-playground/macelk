//! The Electron's ULA: video, the interrupts, the ROM paging register, sound and the cassette interface. (The keyboard
//! and the CPU's clock are the machine's: see electron.rs.)
//!
//! Cycle by cycle at 2MHz, after David Banks's FPGA recreation of the ULA, ElectronULA.vhd (hoglet67/ElectronFpga), whose
//! timings were measured against real machines:
//!
//! - A line is 128 cycles (1024 pixels at 16MHz): pixels in cycles 0-79, hsync in 96-103. A field is 312 lines; pixels on
//!   lines 0-255 (0-249 in the text modes 3 and 6, whose character rows are 10 lines with the last two blank), vsync from
//!   the start of line 281 to the middle of 283.
//! - The display end interrupt comes with hsync on the last line of pixels (255, or 249 in the text modes), the real time
//!   clock interrupt at the start of line 99.
//! - In the 80 column modes (0-3) the ULA reads a byte of screen memory every cycle while it's drawing pixels, and the CPU
//!   can't have the RAM then (see `contending`). Blank lines in modes 3 and 6 aren't contended.
//! - The screen address counts up from the start address (&FE02/&FE03) and wraps from &7FFF to the bottom of the mode's
//!   screen memory.
//!
//! Registers (SHEILA, &FE00-&FE0F, mirrored through &FExx):
//!
//! - &FE00 R: interrupt status (b7 1, b6-2 the sources, b1 power on, b0 any). W: interrupt enable (b6-2)
//! - &FE02/3 W: screen start (&FE02 b7-5 -> address b8-6, &FE03 b5-0 -> b14-9)
//! - &FE04 R: cassette data (clears receive full). W: cassette data (clears transmit empty)
//! - &FE05 W: b6-4 clear high tone, RTC, display end; b3-0 the paged ROM
//! - &FE06 W: sound/cassette counter
//! - &FE07 W: b7 caps lock LED, b6 cassette motor, b5-3 screen mode, b2-1 comms mode (0 cassette in, 1 sound, 2 cassette
//!   out)
//! - &FE08-&FE0F W: palette (a 1 bit turns a colour component off)

use serde::{Deserialize, Serialize};

use crate::state::raw_enum::raw_enum;
use crate::tape::tape::Signal;
use crate::video::VideoUnit;
use crate::video::video_unit::{HSYNC_FLAG, VSYNC_FLAG};

pub mod interrupt {
    pub const POWER_ON_RESET: u8 = 0x02;
    pub const DISPLAY_END: u8 = 0x04;
    pub const RTC: u8 = 0x08;
    pub const RECEIVE_FULL: u8 = 0x10;
    pub const TRANSMIT_EMPTY: u8 = 0x20;
    pub const HIGH_TONE: u8 = 0x40;
}

raw_enum! {
    pub enum CommsMode: u8 { CassetteIn = 0, Sound = 1, CassetteOut = 2, Unused = 3 }
}

pub const CYCLES_PER_LINE: usize = 128;
pub const LINES_PER_FIELD: usize = 312;
pub const CYCLES_PER_FIELD: usize = CYCLES_PER_LINE * LINES_PER_FIELD;
const ACTIVE_CYCLES: usize = 80;
const HSYNC_START: usize = 96;
const HSYNC_END: usize = 104;
const TV_HSYNC_DELAY: usize = 2;
const VSYNC_START_LINE: usize = 281;
const VSYNC_END_LINE: usize = 283;
const RTC_LINE: usize = 99;

/// Which palette bits give each pixel value's red, green and blue (register index * 8 + bit), from ElectronULA.vhd.
#[rustfmt::skip]
const COLOUR_BITS: [(usize, usize, usize); 16] = [
    (8,      8 + 4,  4),          (56,     56 + 4, 48 + 4),
    (8 + 1,  8 + 5,  5),          (56 + 1, 56 + 5, 48 + 5),
    (24,     24 + 4, 16 + 4),     (40,     40 + 4, 32 + 4),
    (24 + 1, 24 + 5, 16 + 5),     (40 + 1, 40 + 5, 32 + 5),
    (8 + 2,  2,      6),          (56 + 2, 48 + 2, 48 + 6),
    (8 + 3,  3,      7),          (56 + 3, 48 + 3, 48 + 7),
    (24 + 2, 16 + 2, 16 + 6),     (40 + 2, 32 + 2, 32 + 6),
    (24 + 3, 16 + 3, 16 + 7),     (40 + 3, 32 + 3, 32 + 7),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElectronULA {
    // Registers
    /// Interrupt sources (bits 2-6) that are pending.
    pub(crate) status: u8,
    pub(crate) enable: u8,
    pub(crate) power_on_reset: bool,
    /// Screen start address (bits 6-14).
    pub(crate) screen_start: u16,
    pub(crate) data_shift: u8,
    /// &FE05 bits 0-3. Pages 8-11 are the ULA's own (8 and 9 the keyboard, 10 and 11 BASIC); once one is selected only
    /// 8-15 can be selected until 12-15 is.
    pub(crate) rom_page: u8,
    pub(crate) counter: u8,
    pub(crate) comms_mode: CommsMode,
    pub(crate) motor_on: bool,
    pub(crate) caps_lock_light: bool,
    pub(crate) screen_mode: u8,
    /// The palette registers (&FE08-&FE0F) inverted, so a 1 is a colour on.
    pub(crate) palette: [u8; 8],
    /// What each 4-bit pixel value shows: 0x0RGB, each component 0 or F.
    colours: [u16; 16],

    // Video state
    pub(crate) h: usize,
    pub(crate) line: usize,
    char_row: usize,
    last_line: bool,
    /// Address bits 6-14 of the start of the character row.
    row_address: usize,
    /// Address bits 3-14 of the next byte.
    byte_address: usize,
    /// The byte being shown (a 40 column mode shows each for two cycles).
    shown: u8,
    /// Frames finished, for the machine to notice a new one.
    pub(crate) field_count: i64,

    // Mode properties, refreshed by `set_mode`.
    bits_per_pixel: u8,
    forty_columns: bool,
    text_mode: bool,
    /// Address bits 11-14 a wrapped address takes.
    mode_base: usize,

    // Sound
    sound_counter: i64,
    sound_bit: bool,

    // Receive (the tone decoder: see `tape_pulse`).
    in_data: bool,
    in_tone: bool,
    in_bits: u8,
    ignore_next: bool,
    /// Low tone slots since the last pulse (two make a 1200Hz cycle).
    low_slots: u8,

    // Transmit: a 1200 baud bit clock, running whatever the comms mode.
    out_bits: u8,
    out_clock: i64,
    /// Bytes read from tape so far (received, then read by the CPU): how tools tell a loader's still loading.
    pub(crate) tape_bytes_read: i64,
    /// Bytes written to tape (in cassette out mode), for saving.
    pub(crate) transmitted: Vec<u8>,
    pub(crate) records_transmitted: bool,
}

impl Default for ElectronULA {
    fn default() -> Self {
        let mut ula = ElectronULA {
            status: 0,
            enable: 0,
            power_on_reset: true,
            screen_start: 0,
            data_shift: 0,
            rom_page: 0,
            counter: 0,
            comms_mode: CommsMode::Sound,
            motor_on: false,
            caps_lock_light: false,
            screen_mode: 0,
            palette: [0; 8],
            colours: [0; 16],
            h: 0,
            line: 0,
            char_row: 0,
            last_line: false,
            row_address: 0,
            byte_address: 0,
            shown: 0,
            field_count: 0,
            bits_per_pixel: 1,
            forty_columns: false,
            text_mode: false,
            mode_base: 0x6,
            sound_counter: 0,
            sound_bit: false,
            in_data: false,
            in_tone: false,
            in_bits: 0,
            ignore_next: false,
            low_slots: 0,
            out_bits: 0,
            out_clock: 0,
            tape_bytes_read: 0,
            transmitted: Vec::new(),
            records_transmitted: false,
        };
        ula.set_mode(0);
        ula.update_colours();
        ula
    }
}

impl ElectronULA {
    // MARK: What it's doing

    /// The paged ROM selected.
    pub fn rom_page(&self) -> u8 {
        self.rom_page
    }

    pub fn motor_on(&self) -> bool {
        self.motor_on
    }

    pub fn caps_lock_light(&self) -> bool {
        self.caps_lock_light
    }

    pub fn screen_mode(&self) -> u8 {
        self.screen_mode
    }

    pub fn counter(&self) -> u8 {
        self.counter
    }

    pub fn comms_mode(&self) -> CommsMode {
        self.comms_mode
    }

    pub fn field_count(&self) -> i64 {
        self.field_count
    }

    /// Bytes read from tape so far.
    pub fn tape_bytes_read(&self) -> i64 {
        self.tape_bytes_read
    }

    /// Whether a save state's ULA is in a state a ULA can be in.
    pub(crate) fn is_valid(&self) -> bool {
        self.h < CYCLES_PER_LINE
            && self.line < LINES_PER_FIELD
            && self.char_row <= 10
            && self.screen_mode < 8
            && self.byte_address <= 0xFFF
            && self.row_address <= 0x1FF
    }

    /// (After a save state.)
    pub(crate) fn refresh_mode(&mut self) {
        self.set_mode(self.screen_mode);
    }

    // MARK: Interrupts

    /// The ULA's IRQ output.
    #[inline(always)]
    pub fn irq(&self) -> bool {
        self.status & self.enable & 0x7C != 0
    }

    pub fn status_register(&self) -> u8 {
        0x80 | (self.status & 0x7C)
            | (if self.power_on_reset { interrupt::POWER_ON_RESET } else { 0 })
            | self.irq() as u8
    }

    // MARK: Registers

    /// A read of &FExx.
    pub fn read(&mut self, address: u16) -> u8 {
        let value = self.peek(address);
        match address & 0x0F {
            0x00 => self.power_on_reset = false,
            0x04 => {
                if self.status & interrupt::RECEIVE_FULL != 0 && self.comms_mode == CommsMode::CassetteIn {
                    self.tape_bytes_read = self.tape_bytes_read.wrapping_add(1);
                }
                self.status &= !interrupt::RECEIVE_FULL;
            }
            _ => {}
        }
        value
    }

    /// What a read would give, without its side effects.
    pub fn peek(&self, address: u16) -> u8 {
        match address & 0x0F {
            0x00 => self.status_register(),
            0x04 => self.data_shift,
            // The Issue 6 ULA's open bus (the Issue 4's gives the OS ROM).
            _ => 0xFE,
        }
    }

    pub fn write(&mut self, address: u16, value: u8) {
        match address & 0x0F {
            0x00 => self.enable = value & 0x7C,
            0x02 => self.screen_start = (self.screen_start & 0x7E00) | ((value & 0xE0) as u16) << 1,
            0x03 => self.screen_start = (self.screen_start & 0x01C0) | ((value & 0x3F) as u16) << 9,
            0x04 => {
                self.data_shift = value;
                self.status &= !interrupt::TRANSMIT_EMPTY;
                if self.records_transmitted && self.comms_mode == CommsMode::CassetteOut {
                    self.transmitted.push(value);
                }
            }
            0x05 => {
                if value & 0x40 != 0 {
                    self.status &= !interrupt::HIGH_TONE;
                }
                if value & 0x20 != 0 {
                    self.status &= !interrupt::RTC;
                }
                if value & 0x10 != 0 {
                    self.status &= !interrupt::DISPLAY_END;
                }
                // While one of the ULA's own pages is selected, only 8-15 are honoured.
                if self.rom_page & 0x0C != 0x08 || value & 0x08 != 0 {
                    self.rom_page = value & 0x0F;
                }
            }
            0x06 => self.counter = value,
            0x07 => {
                self.caps_lock_light = value & 0x80 != 0;
                self.motor_on = value & 0x40 != 0;
                self.set_mode(value >> 3 & 7);
                let mode = CommsMode::ALL[(value >> 1 & 3) as usize];
                if mode != self.comms_mode {
                    self.comms_mode = mode;
                    self.sound_counter = 0;
                    self.reset_receiver();
                }
                // Entering cassette out raises receive full, a quirk games (Southern Belle) depend on.
                if mode == CommsMode::CassetteOut {
                    self.status |= interrupt::RECEIVE_FULL;
                }
                if !self.motor_on {
                    self.reset_receiver();
                }
            }
            // (&FE01 too.)
            index => {
                self.palette[(index & 7) as usize] = !value;
                self.update_colours();
            }
        }
    }

    fn set_mode(&mut self, mode: u8) {
        self.screen_mode = mode;
        (self.bits_per_pixel, self.forty_columns, self.text_mode, self.mode_base) = match mode {
            0 => (1, false, false, 0x6),
            1 => (2, false, false, 0x6),
            2 => (4, false, false, 0x6),
            3 => (1, false, true, 0x8),
            5 => (2, true, false, 0xB),
            6 => (1, true, true, 0xC),
            _ => (1, true, false, 0xB), // 4, and 7 is 4
        };
    }

    fn update_colours(&mut self) {
        let palette = self.palette;
        let on = |bit: usize| palette[bit >> 3] >> (bit & 7) & 1 != 0;
        for (colour, (r, g, b)) in self.colours.iter_mut().zip(COLOUR_BITS) {
            *colour =
                (if on(r) { 0xF00 } else { 0 }) | (if on(g) { 0x0F0 } else { 0 }) | (if on(b) { 0x00F } else { 0 });
        }
    }

    /// The colour a pixel value shows, 0x0RGB.
    pub fn colour(&self, value: usize) -> u16 {
        self.colours[value & 15]
    }

    // MARK: Video

    /// Whether this line has pixels (and the ULA reads screen memory).
    #[inline(always)]
    fn line_has_pixels(&self) -> bool {
        self.line < (if self.text_mode { 250 } else { 256 }) && self.char_row < 8
    }

    /// True while the ULA has the RAM to itself: drawing pixels in an 80 column mode. A CPU access to RAM waits.
    #[inline(always)]
    pub fn contending(&self) -> bool {
        !self.forty_columns && self.h < ACTIVE_CYCLES && self.line_has_pixels()
    }

    /// The address of the next screen byte.
    #[inline(always)]
    pub fn screen_address(&self) -> usize {
        self.byte_address << 3 | (self.char_row & 7)
    }

    #[inline(always)]
    fn wrap_byte_address(&mut self) {
        self.byte_address &= 0xFFF;
        if self.byte_address >> 8 == 0 {
            self.byte_address |= self.mode_base << 8;
        }
    }

    /// Runs one 2MHz cycle of video, writing its 8 pixels into `unit` and raising its interrupts.
    #[inline(always)]
    pub fn tick_video(&mut self, ram: &[u8; 0x8000], unit: &mut VideoUnit) {
        let mut flags = 0;

        if self.h < ACTIVE_CYCLES {
            if self.line_has_pixels() {
                if !self.forty_columns || self.h & 1 == 0 {
                    self.shown = ram[self.screen_address() & 0x7FFF];
                }
                self.emit_pixels(unit);
            } else {
                unit.pixels = [0; 8];
            }
            // The address counts across every line, pixels or not: the blank last line of a text mode's row takes it to the
            // next row.
            if !self.forty_columns || self.h & 1 != 0 {
                self.byte_address += 1;
                self.wrap_byte_address();
            }
        } else {
            unit.pixels = [0; 8];

            // The TV sees hsync 2 cycles late: where the BBC Micro's CRTC puts it, for which TVOutput's window is set, so
            // the picture's centred as on a television (whose line timing centres the Electron's).
            if (HSYNC_START + TV_HSYNC_DELAY..HSYNC_END + TV_HSYNC_DELAY).contains(&self.h) {
                flags |= HSYNC_FLAG;
            }
            if (HSYNC_START..HSYNC_END).contains(&self.h) {
                if self.h == HSYNC_START && self.line == (if self.text_mode { 249 } else { 255 }) {
                    self.status |= interrupt::DISPLAY_END;
                }
                // At the start of hsync the next row starts where this one ended (after its last line), or the line goes
                // back to the start of the row.
                if self.last_line {
                    self.row_address = self.byte_address >> 3;
                } else {
                    self.byte_address = self.row_address << 3;
                    self.wrap_byte_address();
                }
            }
        }
        if (VSYNC_START_LINE..VSYNC_END_LINE).contains(&self.line)
            || self.line == VSYNC_END_LINE && self.h < CYCLES_PER_LINE / 2
        {
            flags |= VSYNC_FLAG;
        }
        unit.pixels[1] = (unit.pixels[1] & 0x0FFF) | flags << 12;

        if self.h == 0 && self.line == RTC_LINE {
            self.status |= interrupt::RTC;
        }

        // The character row moves on at the end of hsync.
        if self.h == HSYNC_END {
            if self.line == LINES_PER_FIELD - 1 || self.last_line {
                self.char_row = 0;
            } else {
                self.char_row += 1;
            }
            self.last_line = self.char_row == (if self.text_mode { 9 } else { 7 });
        }
        if !self.text_mode {
            // VA3 is held at 0 in a graphics mode (Vertical Rupture needs it).
            self.char_row &= 7;
            self.last_line = self.char_row == 7;
        }

        self.h += 1;
        if self.h == CYCLES_PER_LINE {
            self.h = 0;
            self.line += 1;
            if self.line == LINES_PER_FIELD {
                self.line = 0;
                self.field_count = self.field_count.wrapping_add(1);
                self.row_address = (self.screen_start >> 6) as usize;
                self.byte_address = (self.screen_start >> 3) as usize;
                self.wrap_byte_address();
            }
        }
    }

    /// Pixels per byte: 8, 4 or 2; each 16MHz pixel shows the byte's pixel at index (position >> shift).
    #[inline(always)]
    fn emit_pixels(&self, unit: &mut VideoUnit) {
        // (A 40 column mode shows half of the byte each cycle.)
        let wide = self.forty_columns as usize;
        let base = if self.forty_columns { (self.h & 1) * 8 } else { 0 };
        let d = self.shown;
        let bit = |n: usize| (d >> n & 1) as usize;
        match self.bits_per_pixel {
            1 => {
                for (k, pixel) in unit.pixels.iter_mut().enumerate() {
                    let i = (base + k) >> wide;
                    *pixel = self.colours[bit(7 - i & 7) << 3];
                }
            }
            2 => {
                for (k, pixel) in unit.pixels.iter_mut().enumerate() {
                    let i = (base + k) >> (1 + wide) & 3;
                    *pixel = self.colours[bit(7 - i) << 3 | bit(3 - i) << 1];
                }
            }
            _ => {
                for (k, pixel) in unit.pixels.iter_mut().enumerate() {
                    let i = (base + k) >> (2 + wide) & 1;
                    *pixel = self.colours[bit(7 - i) << 3 | bit(5 - i) << 2 | bit(3 - i) << 1 | bit(1 - i)];
                }
            }
        }
    }

    // MARK: Sound

    /// Runs one 2MHz cycle of the sound counter and the cassette's bit clock.
    #[inline(always)]
    pub fn tick_sound(&mut self) {
        if self.comms_mode == CommsMode::Sound {
            if self.sound_counter <= 0 {
                // A tone of 1MHz / (32 * (S + 1)).
                self.sound_counter = 32 * (self.counter as i64 + 1);
                self.sound_bit = !self.sound_bit;
            }
            self.sound_counter -= 1;
        }

        // The transmitter's 1200 baud clock: 2MHz / 1200 is 5000 / 3.
        self.out_clock += 3;
        if self.out_clock >= 5000 {
            self.out_clock -= 5000;
            if self.out_bits == 0 {
                if self.status & interrupt::TRANSMIT_EMPTY == 0 {
                    self.out_bits = 9;
                }
            } else {
                if self.out_bits == 1 {
                    self.status |= interrupt::TRANSMIT_EMPTY;
                }
                self.out_bits -= 1;
            }
        }
    }

    /// The speaker: high or low.
    #[inline(always)]
    pub fn sound_level(&self) -> f32 {
        if self.comms_mode == CommsMode::Sound && self.sound_bit { 1.0 } else { 0.0 }
    }

    // MARK: Cassette

    fn reset_receiver(&mut self) {
        self.in_data = false;
        self.in_tone = false;
        self.in_bits = 0;
        self.ignore_next = false;
        self.low_slots = 0;
    }

    /// A slot of tape went past the head (see Tape): one cycle of 2400Hz, half of 1200Hz, or nothing.
    pub fn tape_slot(&mut self, signal: Signal) {
        if self.comms_mode != CommsMode::CassetteIn || !self.motor_on {
            return;
        }
        match signal {
            Signal::High => {
                self.low_slots = 0;
                self.tape_pulse(false);
            }
            Signal::Low => {
                self.low_slots += 1;
                if self.low_slots == 2 {
                    self.low_slots = 0;
                    self.tape_pulse(true);
                }
            }
            Signal::Silence => self.low_slots = 0,
        }
    }

    /// One cycle of tone: a short one (2400Hz) or a long one (1200Hz). The ULA's tone decoder, as ElectronULA.vhd has it:
    /// high tone, then a start bit (one long), eight data bits (a long, or two shorts), then the stop bit, and either
    /// another start bit or more tone.
    fn tape_pulse(&mut self, long: bool) {
        if !self.in_data && !self.in_tone && !long {
            self.in_tone = true;
            self.in_bits = 0;
            self.status |= interrupt::HIGH_TONE;
        } else if !self.in_data && self.in_tone && long {
            // Start bit.
            self.in_data = true;
            self.in_tone = false;
            self.in_bits = 0;
        } else if self.in_data && self.ignore_next {
            // The second short of a 1.
            self.ignore_next = false;
        } else if self.in_data && self.in_bits < 9 {
            if self.in_bits < 8 {
                self.data_shift = (if long { 0 } else { 0x80 }) | self.data_shift >> 1;
                if self.in_bits == 7 {
                    self.status |= interrupt::RECEIVE_FULL;
                }
            }
            self.ignore_next = !long;
            self.in_bits += 1;
        } else if self.in_data && self.in_bits == 9 {
            self.in_bits = 0;
            if !long {
                self.in_data = false;
                self.in_tone = true;
                self.status |= interrupt::HIGH_TONE;
            }
        }
    }

    // MARK: Reset

    /// BREAK resets the CPU, not the ULA. Power on clears everything.
    pub fn power_on(&mut self) {
        *self = ElectronULA::default();
    }
}
