//! Reading text off the screen.
//!
//! Each character cell is decoded and matched against the OS's font (at &C000 in the OS ROM, as on the BBC Micro), which
//! works for anything the OS printed (in any colours) and gives "?" for cells that aren't characters. Layout comes from the
//! OS's VDU variables, which the Electron OS keeps where the BBC Micro's OS 1.x does. After MacBeeb's
//! BBCMicro+ScreenText.swift.

use super::Electron;

impl Electron {
    /// The 8 rows of the OS font's glyph for `character` (32-126).
    pub fn font_glyph(&self, character: u8) -> [u8; 8] {
        let base = (character as usize - 32) * 8;
        std::array::from_fn(|row| self.os[base + row])
    }

    /// The screen's text, one string per row, trailing spaces removed.
    pub fn screen_text(&self) -> Vec<String> {
        let word = |address: u16| u16::from_le_bytes([self.peek(address), self.peek(address + 1)]) as usize;
        let mode = self.peek(0x355) & 7;
        let top_left = word(0x350);
        let bytes_per_row = word(0x352);
        let bytes_per_character = self.peek(0x34F) as usize;
        let screen_start = 0x8000 - ((self.peek(0x354) as usize) << 8).min(0x8000);
        if ![8, 16, 32].contains(&bytes_per_character) || bytes_per_row == 0 || screen_start < 0x1000 {
            return Vec::new();
        }
        let columns = bytes_per_row / bytes_per_character;
        let rows = if mode == 3 || mode == 6 { 25 } else { 32 };
        let bits_per_pixel = bytes_per_character / 8;
        let glyphs: Vec<([u8; 8], char)> = (32..127).map(|c| (self.font_glyph(c), c as char)).collect();

        let screen_byte = |address: usize| {
            // The screen wraps within screen memory (hardware scrolling).
            let wrapped = if address >= 0x8000 { address - (0x8000 - screen_start) } else { address };
            self.ram[wrapped & 0x7FFF]
        };

        let line = |row: usize| {
            let characters = (0..columns).map(|column| {
                let base = top_left + row * bytes_per_row + column * bytes_per_character;
                // Logical colour of each pixel, 8x8.
                let mut pixels = [[0; 8]; 8];
                let per_byte = 8 / bits_per_pixel;
                for (y, pixels) in pixels.iter_mut().enumerate() {
                    for (x, pixel) in pixels.iter_mut().enumerate() {
                        let b = screen_byte(base + x / per_byte * 8 + y) << (x % per_byte);
                        *pixel = match bits_per_pixel {
                            1 => b >> 7 & 1,
                            2 => (b >> 7 & 1) << 1 | (b >> 3 & 1),
                            _ => (b >> 7 & 1) << 3 | (b >> 5 & 1) << 2 | (b >> 3 & 1) << 1 | (b >> 1 & 1),
                        };
                    }
                }
                recognise(&pixels, &glyphs)
            });
            characters.collect::<String>().trim_end_matches(' ').to_owned()
        };
        (0..rows).map(line).collect()
    }
}

/// Matches a cell against the font, trying each colour in it as the background.
fn recognise(pixels: &[[u8; 8]; 8], glyphs: &[([u8; 8], char)]) -> char {
    let colours = pixels.iter().flatten().fold(0u16, |colours, pixel| colours | 1 << pixel);
    if colours.count_ones() == 1 {
        return ' ';
    }
    for background in (0..16).filter(|colour| colours & 1 << colour != 0) {
        let rows = pixels.map(|row| row.iter().fold(0, |bits, &pixel| bits << 1 | (pixel != background) as u8));
        if let Some((_, character)) = glyphs.iter().find(|(glyph, _)| *glyph == rows) {
            return *character;
        }
    }
    '?'
}
