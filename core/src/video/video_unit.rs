//! The video stream: one `VideoUnit` per 2MHz cycle, i.e. 0.5us of output.
//!
//! Follows b2's VideoDataUnit encoding. Each of the 8 pixels is 16 bits:
//!
//!     bits 12-15: x (extra data), 8-11: red, 4-7: green, 0-3: blue
//!
//! pixels[0].x is the unit type; pixels[1].x holds the sync flags.
//!
//! Teletext units: pixels[0] is the background colour, pixels[1] the foreground, pixels[2] and [3] the glyph bits for the
//! two output rows (6 pixels each, at 12MHz).

use serde::{Deserialize, Serialize};

/// Unit types (pixels[0].x).
pub mod kind {
    pub const BITMAP_16MHZ: u16 = 0;
    pub const BITMAP_12MHZ: u16 = 1;
    pub const TELETEXT: u16 = 2;
}

pub const VSYNC_FLAG: u16 = 1;
pub const HSYNC_FLAG: u16 = 2;

/// XOR value for a pixel under the cursor (inverts RGB).
pub const CURSOR_XOR: u16 = 0x0FFF;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoUnit {
    pub pixels: [u16; 8],
}

impl VideoUnit {
    #[inline(always)]
    pub fn kind(&self) -> u16 {
        self.pixels[0] >> 12
    }

    #[inline(always)]
    pub fn flags(&self) -> u16 {
        self.pixels[1] >> 12
    }

    #[inline(always)]
    pub fn vsync(&self) -> bool {
        self.flags() & VSYNC_FLAG != 0
    }

    #[inline(always)]
    pub fn hsync(&self) -> bool {
        self.flags() & HSYNC_FLAG != 0
    }
}
