use std::fmt;

use serde::{Deserialize, Serialize};

/// An Acorn DFS disc side: the catalogue in sectors 0 and 1, and the files.
///
/// Reads .ssd images, and each side of .dsd images.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DFSDisc {
    title: String,
    boot_option: i64,
    pub files: Vec<DFSFile>,
    /// The side's bytes, in logical sector order. (Changes to the title, boot option and files reach the catalogue
    /// sectors in `image`.)
    #[serde(with = "crate::state::data::bytes")]
    pub(super) data: Vec<u8>,
    /// Sectors on the side, as the catalogue says.
    pub(super) sector_count: usize,
    /// The catalogue's write cycle (BCD), counted up by each change.
    pub(super) write_cycle: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DFSFile {
    pub directory: char,
    pub name: String,
    pub load_address: u32,
    pub execution_address: u32,
    pub length: usize,
    pub start_sector: usize,
    pub locked: bool,
}

impl DFSFile {
    /// "$.NAME" style.
    pub fn full_name(&self) -> String {
        format!("{}.{}", self.directory, self.name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DFSError {
    TooSmall,
    BadCatalogue,
}

impl fmt::Display for DFSError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            DFSError::TooSmall => "too small",
            DFSError::BadCatalogue => "bad catalogue",
        })
    }
}

impl DFSDisc {
    pub const SECTOR_SIZE: usize = 256;
    pub const SECTORS_PER_TRACK: usize = 10;

    /// `data` is one side's sectors in order (track 0 sector 0 first).
    pub fn new(data: Vec<u8>) -> Result<Self, DFSError> {
        if data.len() < 2 * Self::SECTOR_SIZE {
            return Err(DFSError::TooSmall);
        }
        let text = |start: usize, end: usize| {
            let text: String = data[start..end].iter().map(|&c| (c & 0x7F) as char).collect();
            text.trim_matches([' ', '\0']).to_string()
        };
        let entry_bytes = data[0x105] as usize;
        if !entry_bytes.is_multiple_of(8) || entry_bytes > 31 * 8 {
            return Err(DFSError::BadCatalogue);
        }
        let files = (8..=entry_bytes)
            .step_by(8)
            .map(|entry| {
                let directory_byte = data[entry + 7];
                let info = &data[0x100 + entry..0x108 + entry];
                let mixed = info[6];
                // The high bits of load/exec addresses are 2 bits each; &3 means the I/O processor (&FFFF....).
                let extend = |low: [u8; 2], high: u8| {
                    let low = u16::from_le_bytes(low) as u32;
                    if high == 3 { 0xFFFF_0000 | low } else { (high as u32) << 16 | low }
                };
                DFSFile {
                    directory: (directory_byte & 0x7F) as char,
                    name: text(entry, entry + 7),
                    load_address: extend([info[0], info[1]], mixed >> 2 & 3),
                    execution_address: extend([info[2], info[3]], mixed >> 6 & 3),
                    length: info[4] as usize | (info[5] as usize) << 8 | (mixed as usize >> 4 & 3) << 16,
                    start_sector: info[7] as usize | (mixed as usize & 3) << 8,
                    locked: directory_byte & 0x80 != 0,
                }
            })
            .collect();
        Ok(DFSDisc {
            title: text(0, 8) + &text(0x100, 0x104),
            boot_option: (data[0x106] >> 4 & 3) as i64,
            files,
            sector_count: (data[0x106] as usize & 3) << 8 | data[0x107] as usize,
            write_cycle: data[0x104],
            data,
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn set_title(&mut self, title: &str) {
        self.title = title.to_string();
        self.count_write();
    }

    /// *OPT 4 setting: 0 none, 1 *LOAD, 2 *RUN, 3 *EXEC !BOOT.
    pub fn boot_option(&self) -> i64 {
        self.boot_option
    }

    pub fn set_boot_option(&mut self, option: i64) {
        self.boot_option = option;
        self.count_write();
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn sector_count(&self) -> usize {
        self.sector_count
    }

    /// Sides of an .ssd (1 side) or .dsd (2 sides, interleaved by track).
    pub fn sides(image: &[u8], double_sided: bool) -> Result<Vec<DFSDisc>, DFSError> {
        if !double_sided {
            return Ok(vec![DFSDisc::new(image.to_vec())?]);
        }
        let mut sides = [Vec::new(), Vec::new()];
        for (n, track) in image.chunks(Self::SECTOR_SIZE * Self::SECTORS_PER_TRACK).enumerate() {
            sides[n & 1].extend_from_slice(track);
        }
        sides.into_iter().filter(|side| !side.is_empty()).map(DFSDisc::new).collect()
    }

    pub fn file_named(&self, name: &str) -> Option<&DFSFile> {
        let (directory, leaf) = match name.split_once('.') {
            Some((directory, leaf)) if directory.chars().count() == 1 && !leaf.is_empty() => (directory, leaf),
            _ => ("$", name),
        };
        self.files.iter().find(|file| {
            file.directory.to_uppercase().to_string() == directory.to_uppercase()
                && file.name.to_uppercase() == leaf.to_uppercase()
        })
    }

    pub fn contents(&self, file: &DFSFile) -> Vec<u8> {
        let start = file.start_sector * Self::SECTOR_SIZE;
        let end = (start + file.length).min(self.data.len());
        if start < end { self.data[start..end].to_vec() } else { Vec::new() }
    }
}
