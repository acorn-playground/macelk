//! SAA5050 teletext character generator (Mode 7).
//!
//! A port of b2's teletext.cpp (Copyright (C) Tom Seddon, GPLv3). Glyphs are 6 pixels wide, scaled to 12 with the chip's
//! character rounding, and two output rows are produced per scanline (one per interlaced field).
//!
//! The data sheet says LOSE to display is "typically" 2.6us, modelled by a buffer that delays output by 4 units (2us).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use super::teletext_font::TELETEXT_ALPHA_FONT;
use super::video_unit::{VideoUnit, kind};
use crate::state::raw_enum::raw_enum;

raw_enum! {
    pub enum Charset: u8 { Alpha = 0, ContiguousGraphics = 1, SeparatedGraphics = 2 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Output {
    fg: u8,
    bg: u8,
    data0: u8,
    data1: u8,
}

const FLASH_OFF_FRAMES: u8 = 16;
const FLASH_CYCLE_FRAMES: u8 = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SAA5050 {
    raster_line: u8,
    frame: u8,
    output: [Output; 8],
    write_index: usize,
    read_index: usize,
    charset: Charset,
    graphics_charset: Charset,
    fg: u8,
    bg: u8,
    last_graphics_data0: u16,
    last_graphics_data1: u16,
    raster_shift: u8,
    raster_offset: u8,
    any_double_height: bool,
    conceal: bool,
    hold: bool,
    text_visible: bool,
    frame_flash_visible: bool,
}

impl Default for SAA5050 {
    fn default() -> Self {
        let mut saa = SAA5050 {
            raster_line: 0,
            frame: 0,
            output: [Output::default(); 8],
            write_index: 4,
            read_index: 0,
            charset: Charset::Alpha,
            graphics_charset: Charset::ContiguousGraphics,
            fg: 0,
            bg: 0,
            last_graphics_data0: 0,
            last_graphics_data1: 0,
            raster_shift: 0,
            raster_offset: 0,
            any_double_height: false,
            conceal: false,
            hold: false,
            text_visible: false,
            frame_flash_visible: false,
        };
        // Cheaty reset.
        saa.end_of_line();
        saa.raster_line = 0;
        saa
    }
}

impl SAA5050 {
    #[inline]
    pub fn byte(&mut self, input: u8, dispen: bool) {
        let value = input & 0x7F;
        let (mut data0, mut data1) = (0, 0);
        let fg_for_output = self.fg;

        if value < 32 {
            if !self.conceal && self.hold {
                (data0, data1) = self.last_graphics();
            }
            match value {
                // alpha colour
                0x01..=0x07 => {
                    self.fg = value;
                    self.charset = Charset::Alpha;
                    self.conceal = false;
                    self.clear_last_graphics();
                }
                0x08 => self.text_visible = self.frame_flash_visible, // flash
                0x09 => self.text_visible = true,                     // steady
                // normal height; the change clears held graphics
                0x0C => {
                    if self.raster_shift != 0 {
                        (data0, data1) = (0, 0);
                        self.clear_last_graphics();
                    }
                    self.raster_shift = 0;
                }
                // double height
                0x0D => {
                    if self.raster_shift != 1 {
                        (data0, data1) = (0, 0);
                        self.clear_last_graphics();
                    }
                    self.any_double_height = true;
                    self.raster_shift = 1;
                }
                // graphics colour
                0x11..=0x17 => {
                    self.fg = value & 7;
                    self.conceal = false;
                    self.charset = self.graphics_charset;
                }
                // conceal display
                0x18 => {
                    self.conceal = true;
                    (data0, data1) = self.glyph(value);
                }
                // contiguous graphics
                0x19 => {
                    self.graphics_charset = Charset::ContiguousGraphics;
                    if self.charset == Charset::SeparatedGraphics {
                        self.charset = self.graphics_charset;
                    }
                }
                // separated graphics
                0x1A => {
                    self.graphics_charset = Charset::SeparatedGraphics;
                    if self.charset == Charset::ContiguousGraphics {
                        self.charset = self.graphics_charset;
                    }
                }
                0x1C => self.bg = 0,       // black background
                0x1D => self.bg = self.fg, // new background
                // hold graphics
                0x1E => {
                    self.hold = true;
                    (data0, data1) = self.last_graphics();
                }
                0x1F => self.hold = false, // release graphics
                _ => {}
            }
            // (Conceal is displayed like a character, so skips this.)
            if !self.hold && value != 0x18 {
                self.clear_last_graphics();
            }
        } else {
            (data0, data1) = self.glyph(value);
        }

        if !dispen {
            (data0, data1) = (0, 0);
        }

        let output = Output { fg: fg_for_output, bg: self.bg, data0: data0 as u8, data1: data1 as u8 };
        self.output[self.write_index & 7] = output;
        self.output[(self.write_index + 1) & 7] =
            Output { data0: (data0 >> 6) as u8, data1: (data1 >> 6) as u8, ..output };
        self.write_index = (self.write_index + 2) & 7;
    }

    fn last_graphics(&self) -> (u16, u16) {
        (self.last_graphics_data0, self.last_graphics_data1)
    }

    fn clear_last_graphics(&mut self) {
        self.last_graphics_data0 = 0;
        self.last_graphics_data1 = 0;
    }

    /// The glyph rows for a displayable character (or a conceal code).
    #[inline]
    fn glyph(&mut self, value: u8) -> (u16, u16) {
        let (mut data0, mut data1) = (0, 0);
        let glyph_raster = self.raster_line.wrapping_add(self.raster_offset) >> self.raster_shift;
        if glyph_raster < 20 && !self.conceal && self.text_visible {
            let base = (self.charset as usize * 96 + value as usize - 32) * 20 + glyph_raster as usize;
            data0 = FONT[base];
            // (The font has a spare row, for the row after its last: double height never asks for it.)
            data1 = FONT[base + (self.raster_shift == 0) as usize];
        }
        if value & 0x20 != 0 && self.charset != Charset::Alpha && !self.conceal {
            self.last_graphics_data0 = data0;
            self.last_graphics_data1 = data1;
        }
        (data0, data1)
    }

    /// One char is 2 units wide.
    ///
    /// `palette`: the colours (VideoNuLA's, which programs can change, or the stock ones), as b2 has it.
    #[inline]
    pub fn emit_pixels(&mut self, unit: &mut VideoUnit, palette: &[u16; 16]) {
        let o = self.output[self.read_index & 7];
        unit.pixels[0] = palette[(o.bg & 15) as usize] | kind::TELETEXT << 12;
        unit.pixels[1] = palette[(o.fg & 15) as usize];
        unit.pixels[2] = o.data0 as u16;
        unit.pixels[3] = o.data1 as u16;
        self.read_index = (self.read_index + 1) & 7;
    }

    pub fn start_of_line(&mut self) {
        self.conceal = false;
        self.fg = 7;
        self.bg = 0;
        self.graphics_charset = Charset::ContiguousGraphics;
        self.charset = Charset::Alpha;
        self.clear_last_graphics();
        self.hold = false;
        self.text_visible = true;
        self.raster_shift = 0;
        self.read_index = 0;
        self.write_index = 4;
        self.output = [Output::default(); 8];
    }

    pub fn end_of_line(&mut self) {
        self.bg = 0;
        self.raster_line = self.raster_line.wrapping_add(2);
        if self.raster_line >= 20 {
            self.raster_line -= 20;
            // Use second row of double height.
            self.raster_offset = if self.any_double_height && self.raster_offset == 0 { 20 } else { 0 };
            self.any_double_height = false;
        }
    }

    pub fn vsync(&mut self) {
        self.raster_line = 0;
        self.frame = self.frame.wrapping_add(1);
        if self.frame >= FLASH_CYCLE_FRAMES {
            self.frame = 0;
        }
        self.frame_flash_visible = self.frame >= FLASH_OFF_FRAMES;
        self.any_double_height = false;
        self.raster_offset = 0;
    }
}

// Font

/// 12-pixel-wide rounded glyph rows, [charset][char - 32][row 0..<20], and one more row.
static FONT: LazyLock<Vec<u16>> = LazyLock::new(|| {
    let mut font = Vec::with_capacity(3 * 96 * 20 + 1);
    for &charset in Charset::ALL {
        for ch in 32..128 {
            font.extend((0..20).map(|y| rounded_row(charset, ch, y)));
        }
    }
    font.push(0);
    font
});

fn font_byte(charset: Charset, ch: u8, y: usize) -> u8 {
    if charset == Charset::Alpha || ch & 0x20 == 0 {
        return TELETEXT_ALPHA_FONT[(ch as usize - 32) * 10 + y];
    }
    let separated = charset == Charset::SeparatedGraphics;
    if separated && [2, 6, 9].contains(&y) {
        return 0;
    }
    let (lmask, rmask) = match y {
        0..3 => (0x01, 0x02),
        3..7 => (0x04, 0x08),
        _ => (0x10, 0x40),
    };
    let mut byte = 0;
    if ch & lmask != 0 {
        byte |= 7;
    }
    if ch & rmask != 0 {
        byte |= 7 << 3;
    }
    if separated { byte & !(1 << 0 | 1 << 3) } else { byte }
}

fn wide_row(charset: Charset, ch: u8, y: i32) -> u16 {
    if !(0..20).contains(&y) {
        return 0;
    }
    let byte = font_byte(charset, ch, y as usize / 2);
    (0..6).filter(|i| byte & 1 << i != 0).map(|i| 3 << (2 * i)).sum()
}

/// Character rounding: fills in diagonals using the neighbouring row.
fn rounded_row(charset: Charset, ch: u8, y: i32) -> u16 {
    let a = wide_row(charset, ch, y);
    let should_round = charset == Charset::Alpha || ch & 0x20 == 0;
    if !should_round {
        return a;
    }
    let b = wide_row(charset, ch, y - 1 + y % 2 * 2);
    a | (a >> 1 & b & !(b >> 1)) | (a << 1 & b & !(b << 1))
}
