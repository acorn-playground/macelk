//! A simulated PAL monitor: turns the video stream into frames, locking onto the sync signals in the stream as a real TV
//! would.
//!
//! A port of b2's TVOutput.cpp (Copyright (C) Tom Seddon, GPLv3).
//!
//! Output is `WIDTH` x `HEIGHT` 32-bit pixels, 0x00RRGGBB (BGRA in memory on little-endian), with each scanline doubled.

use super::video_unit::{VideoUnit, kind};

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    VerticalRetrace,
    VerticalRetraceWait,
    Scanout,
    HorizontalRetrace,
    HorizontalRetraceWait,
    BackPorch,
}

const UNITS_PER_SECOND: i64 = 2_000_000;
const MIN_UNITS_BETWEEN_VERTICAL_RETRACE: i64 = UNITS_PER_SECOND / 65;
const MAX_UNITS_BETWEEN_VERTICAL_RETRACE: i64 = UNITS_PER_SECOND / 45;
const HORIZONTAL_RETRACE_CYCLES: u32 = 2 * 4;
const BACK_PORCH_CYCLES: u32 = 2 * 8;
const SCAN_OUT_CYCLES: u32 = 2 * 52;
const VERTICAL_RETRACE_SCANLINES: u32 = 12;
const SCANLINE_CYCLES: u32 = HORIZONTAL_RETRACE_CYCLES + BACK_PORCH_CYCLES + SCAN_OUT_CYCLES;
/// If this many lines are scanned without a vertical retrace, the TV retraces anyway.
const MAX_SCANNED_LINES: usize = 500;

/// A rectangle of TV pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

const NOTHING_DISPLAYED: ((usize, usize), (usize, usize)) = ((usize::MAX, usize::MAX), (0, 0));

pub struct TVOutput {
    state: State,
    x: usize,
    y: usize,
    state_timer: u32,
    total_units: i64,
    last_retrace_start: i64,
    line_offset: usize,

    /// The frame being scanned out. One extra row so interlaced output can overrun.
    pixels: Vec<u32>,
    last_frame: Vec<u32>,
    frame_count: u64,

    records_metadata: bool,
    metadata: Vec<u32>,
    last_metadata: Vec<u32>,

    last_display_area: Option<Area>,
    /// The display area so far in the frame being scanned out: its least and greatest x and y.
    display: ((usize, usize), (usize, usize)),

    /// blend[i * 16 + j]: gamma-corrected 8-bit blend of 1/3 i and 2/3 j (4-bit inputs), for scaling 12MHz pixels to the
    /// 16MHz grid.
    blend: [u8; 256],
}

impl Default for TVOutput {
    fn default() -> Self {
        const GAMMA: f64 = 2.2;
        let mut blend = [0; 256];
        for i in 0..16 {
            for j in 0..16 {
                let a = (i as f64 / 15.0).powf(GAMMA);
                let b = (j as f64 / 15.0).powf(GAMMA);
                let value = ((a + b + b) / 3.0).powf(1.0 / GAMMA);
                // (Saturates at 0 and 255.)
                blend[i * 16 + j] = if value >= 1.0 { 255 } else { (value * 255.0) as u8 };
            }
        }
        TVOutput {
            state: State::VerticalRetrace,
            x: 0,
            y: 0,
            state_timer: 0,
            total_units: 0,
            last_retrace_start: 0,
            line_offset: 0,
            pixels: vec![0; Self::WIDTH * (Self::HEIGHT + 1)],
            last_frame: vec![0; Self::WIDTH * Self::HEIGHT],
            frame_count: 0,
            records_metadata: false,
            metadata: Vec::new(),
            last_metadata: Vec::new(),
            last_display_area: None,
            display: NOTHING_DISPLAYED,
            blend,
        }
    }
}

impl TVOutput {
    pub const WIDTH: usize = 736;
    pub const HEIGHT: usize = 288 * 2;
    /// Cells of 8 pixels by one scanline: what produced each (see `update`'s `metadata`).
    pub const METADATA_WIDTH: usize = Self::WIDTH / 8;
    pub const METADATA_HEIGHT: usize = Self::HEIGHT / 2;

    /// The last complete frame, copied at the start of each vertical retrace.
    pub fn last_frame(&self) -> &[u32] {
        &self.last_frame
    }

    /// Incremented each time `last_frame` is updated.
    #[inline]
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }

    /// The frame being scanned out, as far as the beam has got: above it this field, below it the last one.
    pub fn current_frame(&self) -> &[u32] {
        &self.pixels[..Self::WIDTH * Self::HEIGHT]
    }

    pub fn records_metadata(&self) -> bool {
        self.records_metadata
    }

    /// Set to record where each cell came from (for the debugger).
    pub fn set_records_metadata(&mut self, on: bool) {
        self.records_metadata = on;
        if on {
            self.metadata.resize(Self::METADATA_WIDTH * (Self::METADATA_HEIGHT + 1), 0);
        } else {
            self.last_metadata = Vec::new();
        }
    }

    /// The last complete frame's metadata, when recording it.
    pub fn last_metadata(&self) -> &[u32] {
        &self.last_metadata
    }

    /// Where the CRTC displayed in the last complete frame, inside the border: None if it displayed nothing.
    pub fn last_display_area(&self) -> Option<Area> {
        self.last_display_area
    }

    #[inline(always)]
    fn expand(p: u16) -> u32 {
        let p = p as u32;
        let (b, g, r) = (p & 0xF, p >> 4 & 0xF, p >> 8 & 0xF);
        (b | b << 4) | (g | g << 4) << 8 | (r | r << 4) << 16
    }

    #[inline(always)]
    fn blend_pixels(&self, p: u16, q: u16) -> u32 {
        let blend = |shift: u32| self.blend[((p >> shift & 0xF) << 4 | (q >> shift & 0xF)) as usize] as u32;
        blend(0) | blend(4) << 8 | blend(8) << 16
    }

    #[inline(always)]
    fn is_good_vsync(&self, unit_index: i64) -> bool {
        let since = unit_index - self.last_retrace_start;
        // If it's the first vsync ever, assume it's a good one.
        (MIN_UNITS_BETWEEN_VERTICAL_RETRACE..=MAX_UNITS_BETWEEN_VERTICAL_RETRACE).contains(&since)
            || self.last_retrace_start == 0
    }

    /// Consumes one unit of video. `metadata`: what produced it, if that's being recorded. `display`: the CRTC's display
    /// enable, for `last_display_area`.
    #[inline]
    pub fn update(&mut self, unit: &VideoUnit, metadata: u32, display: bool) {
        let unit_index = self.total_units;
        self.total_units += 1;

        match self.state {
            State::Scanout => {
                if unit.vsync() && self.is_good_vsync(unit_index) {
                    self.state = State::VerticalRetrace;
                    return;
                }
                if unit.hsync() {
                    self.state = State::HorizontalRetrace;
                    return;
                }
                if self.x < Self::WIDTH && self.y < Self::HEIGHT {
                    self.scan_out(unit);
                    if display {
                        let (min, max) = &mut self.display;
                        *min = (min.0.min(self.x), min.1.min(self.y));
                        *max = (max.0.max(self.x), max.1.max(self.y));
                    }
                    if !self.metadata.is_empty() {
                        self.metadata[(self.y >> 1) * Self::METADATA_WIDTH + (self.x >> 3)] = metadata;
                    }
                }
                self.x += 8;
                self.state_timer += 1;
                if self.state_timer > SCAN_OUT_CYCLES {
                    self.state = State::HorizontalRetrace;
                }
            }

            State::VerticalRetrace => {
                self.finish_frame();
                self.last_retrace_start = unit_index;
                // Odd fields start at y=0, even fields at y=2: no visible interlace.
                self.y = if self.x >= Self::WIDTH / 2 { 0 } else { 2 };
                self.state = State::VerticalRetraceWait;
                self.x = 0;
                self.line_offset = self.y * Self::WIDTH;
                self.state_timer = 1;
            }

            State::VerticalRetraceWait => {
                // Ignore everything.
                self.state_timer += 1;
                if self.state_timer > VERTICAL_RETRACE_SCANLINES * SCANLINE_CYCLES {
                    self.state_timer = 0;
                    self.state = State::Scanout;
                }
            }

            State::HorizontalRetrace => {
                self.x = 0;
                self.y += 2;
                if self.y >= 2 * MAX_SCANNED_LINES {
                    // Vertical blank time anyway.
                    self.state = State::VerticalRetrace;
                    return;
                }
                self.line_offset += Self::WIDTH * 2;
                self.state_timer = 2; // +1 for scanout, +1 for this state
                self.state = State::HorizontalRetraceWait;
            }

            State::HorizontalRetraceWait => {
                // Ignore input.
                self.state_timer += 1;
                if self.state_timer >= HORIZONTAL_RETRACE_CYCLES {
                    self.state_timer = 0;
                    self.state = State::BackPorch;
                }
            }

            State::BackPorch => {
                // Ignore input.
                self.state_timer += 1;
                if self.state_timer >= BACK_PORCH_CYCLES {
                    self.state_timer = 0;
                    self.state = State::Scanout;
                }
            }
        }
    }

    #[cold]
    fn finish_frame(&mut self) {
        self.last_frame.copy_from_slice(&self.pixels[..Self::WIDTH * Self::HEIGHT]);
        self.frame_count += 1;
        if self.records_metadata {
            self.last_metadata.clear();
            self.last_metadata.extend_from_slice(&self.metadata[..Self::METADATA_WIDTH * Self::METADATA_HEIGHT]);
        }
        let (min, max) = self.display;
        self.last_display_area = (min.0 != usize::MAX).then(|| Area {
            x: min.0,
            y: min.1,
            width: max.0 - min.0 + 8,
            height: max.1 - min.1 + 2,
        });
        self.display = NOTHING_DISPLAYED;
    }

    #[inline(always)]
    fn scan_out(&mut self, unit: &VideoUnit) {
        let p = &unit.pixels;
        let (row0, row1) = match unit.kind() {
            // 6 pixels per row at 12MHz, scaled to 8.
            kind::TELETEXT => {
                let (bg, fg) = (p[0] & 0x0FFF, p[1] & 0x0FFF);
                (self.teletext_row(p[2], fg, bg), self.teletext_row(p[3], fg, bg))
            }
            kind::BITMAP_12MHZ => {
                let row = self.twelve_mhz_row([p[0], p[1], p[2], p[3], p[4], p[5]]);
                (row, row)
            }
            _ => {
                let row = p.map(Self::expand);
                (row, row)
            }
        };
        let at = self.line_offset + self.x;
        self.pixels[at..at + 8].copy_from_slice(&row0);
        self.pixels[at + Self::WIDTH..at + Self::WIDTH + 8].copy_from_slice(&row1);
    }

    /// 000 011 112 222 333 344 445 555
    #[inline(always)]
    fn twelve_mhz_row(&self, c: [u16; 6]) -> [u32; 8] {
        [
            Self::expand(c[0]),
            self.blend_pixels(c[0], c[1]),
            self.blend_pixels(c[2], c[1]),
            Self::expand(c[2]),
            Self::expand(c[3]),
            self.blend_pixels(c[3], c[4]),
            self.blend_pixels(c[5], c[4]),
            Self::expand(c[5]),
        ]
    }

    #[inline(always)]
    fn teletext_row(&self, bits: u16, fg: u16, bg: u16) -> [u32; 8] {
        self.twelve_mhz_row(std::array::from_fn(|i| if bits >> i & 1 != 0 { fg } else { bg }))
    }
}
