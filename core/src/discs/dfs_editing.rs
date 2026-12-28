//! Changing a DFS side's files from outside the BBC, as DFS itself would: files are contiguous runs of sectors,
//! catalogued highest first.

use std::cmp::Reverse;
use std::fmt;

use super::dfs_disc::{DFSDisc, DFSFile};

/// Why a change to a disc's files can't be made: the filing system's own errors, mostly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscEditError {
    BadName(String),
    FileExists(String),
    Locked(String),
    NotFound(String),
    CatalogueFull,
    DiscFull,
    DirectoryNotEmpty(String),
    NotFormatted,
}

impl fmt::Display for DiscEditError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DiscEditError::BadName(name) => write!(f, "“{name}” isn’t a name the disc can hold."),
            DiscEditError::FileExists(name) => write!(f, "There’s already a file or directory called “{name}”."),
            DiscEditError::Locked(name) => write!(f, "“{name}” is locked."),
            DiscEditError::NotFound(name) => write!(f, "There’s no “{name}” on the disc."),
            DiscEditError::CatalogueFull => f.write_str("The catalogue is full."),
            DiscEditError::DiscFull => f.write_str("There isn’t room on the disc."),
            DiscEditError::DirectoryNotEmpty(name) => write!(f, "The directory “{name}” isn’t empty."),
            DiscEditError::NotFormatted => f.write_str("The disc isn’t formatted for this filing system."),
        }
    }
}

impl DFSDisc {
    pub const MAX_FILES: usize = 31;
    pub const MAX_NAME_LENGTH: usize = 7;

    /// Sectors a file takes.
    fn sectors(length: usize) -> usize {
        length.div_ceil(Self::SECTOR_SIZE)
    }

    pub fn free_sectors(&self) -> usize {
        let used: usize = self.files.iter().map(|file| Self::sectors(file.length)).sum();
        self.sector_count.saturating_sub(2 + used)
    }

    /// Whether `name` (without its directory) is one DFS accepts.
    pub fn is_valid_name(name: &str) -> bool {
        !name.is_empty() && name.chars().count() <= Self::MAX_NAME_LENGTH && name.chars().all(Self::is_valid_directory)
    }

    /// Whether `c` can be in a name, which is also whether it can be a directory.
    pub fn is_valid_directory(c: char) -> bool {
        c > ' ' && c < '\x7F' && !".:\"#*".contains(c)
    }

    fn index_of(&self, directory: char, name: &str) -> Option<usize> {
        self.files.iter().position(|file| {
            file.directory.eq_ignore_ascii_case(&directory) && file.name.to_uppercase() == name.to_uppercase()
        })
    }

    fn index_of_file(&self, file: &DFSFile) -> Result<usize, DiscEditError> {
        self.index_of(file.directory, &file.name).ok_or_else(|| DiscEditError::NotFound(file.full_name()))
    }

    /// Saves a file, replacing an unlocked one of the same name, in the first gap big enough (compacting the side if
    /// there's none).
    pub fn save(
        &mut self,
        directory: char,
        name: &str,
        load_address: u32,
        execution_address: u32,
        contents: &[u8],
        locked: bool,
    ) -> Result<(), DiscEditError> {
        if !Self::is_valid_name(name) || !Self::is_valid_directory(directory) {
            return Err(DiscEditError::BadName(name.to_string()));
        }
        if self.sector_count <= 2 || self.data.len() < 2 * Self::SECTOR_SIZE {
            return Err(DiscEditError::NotFormatted);
        }
        let mut side = self.clone();
        side.pad_to_size();
        if let Some(existing) = side.index_of(directory, name) {
            if side.files[existing].locked {
                return Err(DiscEditError::Locked(format!("{directory}.{name}")));
            }
            side.files.remove(existing);
        }
        if side.files.len() >= Self::MAX_FILES {
            return Err(DiscEditError::CatalogueFull);
        }
        let needed = Self::sectors(contents.len());
        let start = match side.free_run(needed) {
            Some(start) => start,
            None => {
                side.compact()?;
                side.free_run(needed).ok_or(DiscEditError::DiscFull)?
            }
        };
        let offset = start * Self::SECTOR_SIZE;
        side.data[offset..offset + contents.len()].copy_from_slice(contents);
        side.files.push(DFSFile {
            directory,
            name: name.to_string(),
            load_address,
            execution_address,
            length: contents.len(),
            start_sector: start,
            locked,
        });
        side.count_write();
        *self = side;
        Ok(())
    }

    /// The first run of `count` free sectors.
    fn free_run(&self, count: usize) -> Option<usize> {
        let mut files: Vec<&DFSFile> = self.files.iter().collect();
        files.sort_by_key(|file| file.start_sector);
        let mut candidate = 2;
        for file in files {
            if file.start_sector >= candidate + count {
                return Some(candidate);
            }
            candidate = candidate.max(file.start_sector + Self::sectors(file.length));
        }
        (self.sector_count >= candidate + count).then_some(candidate)
    }

    /// Moves the files down to close the gaps, as *COMPACT does. (It can't if the catalogue has files past the end.)
    pub fn compact(&mut self) -> Result<(), DiscEditError> {
        let mut order: Vec<usize> = (0..self.files.len()).collect();
        order.sort_by_key(|&i| self.files[i].start_sector);
        let mut next = 2;
        for i in order {
            let count = Self::sectors(self.files[i].length);
            let start = self.files[i].start_sector;
            if start != next {
                if (start.max(next) + count) * Self::SECTOR_SIZE > self.data.len() {
                    return Err(DiscEditError::DiscFull);
                }
                let from = start * Self::SECTOR_SIZE;
                self.data.copy_within(from..from + count * Self::SECTOR_SIZE, next * Self::SECTOR_SIZE);
                self.files[i].start_sector = next;
            }
            next += count;
        }
        Ok(())
    }

    pub fn delete(&mut self, file: &DFSFile) -> Result<(), DiscEditError> {
        let i = self.index_of_file(file)?;
        if self.files[i].locked {
            return Err(DiscEditError::Locked(file.full_name()));
        }
        self.files.remove(i);
        self.count_write();
        Ok(())
    }

    pub fn rename(&mut self, file: &DFSFile, directory: char, name: &str) -> Result<(), DiscEditError> {
        if !Self::is_valid_name(name) || !Self::is_valid_directory(directory) {
            return Err(DiscEditError::BadName(name.to_string()));
        }
        let i = self.index_of_file(file)?;
        if self.index_of(directory, name).is_some_and(|other| other != i) {
            return Err(DiscEditError::FileExists(format!("{directory}.{name}")));
        }
        self.files[i].directory = directory;
        self.files[i].name = name.to_string();
        self.count_write();
        Ok(())
    }

    /// Changes a file's addresses and lock (which DFS allows when locked).
    pub fn update(
        &mut self,
        file: &DFSFile,
        load_address: u32,
        execution_address: u32,
        locked: bool,
    ) -> Result<(), DiscEditError> {
        let i = self.index_of_file(file)?;
        self.files[i].load_address = load_address;
        self.files[i].execution_address = execution_address;
        self.files[i].locked = locked;
        self.count_write();
        Ok(())
    }

    fn pad_to_size(&mut self) {
        let size = self.sector_count * Self::SECTOR_SIZE;
        if self.data.len() < size {
            self.data.resize(size, 0);
        }
    }

    /// The side's sectors with the catalogue as it now stands.
    pub fn image(&self) -> Vec<u8> {
        let mut bytes = self.data.clone();
        if bytes.len() < 2 * Self::SECTOR_SIZE {
            bytes.resize(2 * Self::SECTOR_SIZE, 0);
        }
        let title = self.title().as_bytes();
        for i in 0..12 {
            bytes[if i < 8 { i } else { 0x100 + i - 8 }] = title.get(i).copied().unwrap_or(0);
        }
        bytes[0x104] = self.write_cycle;
        bytes[0x105] = (self.files.len() * 8) as u8;
        bytes[0x106] = (self.boot_option() as u8 & 3) << 4 | (self.sector_count >> 8) as u8 & 3;
        bytes[0x107] = self.sector_count as u8;
        let high = |address: u32| if address >= 0xFFFF_0000 { 3 } else { (address >> 16) as u8 & 3 };
        // The slots no longer used are cleared.
        bytes[8..0x100].fill(0);
        bytes[0x108..0x200].fill(0);
        // Highest start sector first, as DFS keeps them.
        let mut files: Vec<&DFSFile> = self.files.iter().collect();
        files.sort_by_key(|file| Reverse(file.start_sector));
        for (n, file) in files.into_iter().take(Self::MAX_FILES).enumerate() {
            let entry = 8 + n * 8;
            let name = file.name.as_bytes();
            for i in 0..7 {
                bytes[entry + i] = name.get(i).copied().unwrap_or(b' ');
            }
            let directory = if file.directory.is_ascii() { file.directory as u8 } else { b'$' };
            bytes[entry + 7] = directory | if file.locked { 0x80 } else { 0 };
            let info = &mut bytes[0x108 + n * 8..0x110 + n * 8];
            info[0..2].copy_from_slice(&(file.load_address as u16).to_le_bytes());
            info[2..4].copy_from_slice(&(file.execution_address as u16).to_le_bytes());
            info[4..6].copy_from_slice(&(file.length as u16).to_le_bytes());
            info[6] = high(file.execution_address) << 6
                | ((file.length >> 16) as u8 & 3) << 4
                | high(file.load_address) << 2
                | (file.start_sector >> 8) as u8 & 3;
            info[7] = file.start_sector as u8;
        }
        bytes
    }

    /// Counts the write cycle on, in BCD as DFS keeps it.
    pub(super) fn count_write(&mut self) {
        self.write_cycle = next_bcd(self.write_cycle);
    }

    /// An .ssd of one side, or a .dsd of two, interleaved by track.
    pub fn image_of_sides(sides: &[DFSDisc]) -> Vec<u8> {
        let [first, second] = sides else { return sides.first().map(DFSDisc::image).unwrap_or_default() };
        let track_size = Self::SECTOR_SIZE * Self::SECTORS_PER_TRACK;
        let images = [first.image(), second.image()];
        let tracks = images.iter().map(|image| image.len().div_ceil(track_size)).max().unwrap_or(0);
        let mut result = Vec::with_capacity(2 * tracks * track_size);
        for track in 0..tracks {
            for image in &images {
                let start = (track * track_size).min(image.len());
                let end = (start + track_size).min(image.len());
                result.extend_from_slice(&image[start..end]);
                result.resize(result.len() + track_size - (end - start), 0);
            }
        }
        result
    }
}

/// The number after `bcd`, of two BCD digits.
pub(super) fn next_bcd(bcd: u8) -> u8 {
    let decimal = ((bcd >> 4) as u32 * 10 + (bcd & 0xF) as u32 + 1) % 100;
    ((decimal / 10) << 4 | decimal % 10) as u8
}
