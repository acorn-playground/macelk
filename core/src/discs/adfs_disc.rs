use std::fmt;

use serde::{Deserialize, Serialize};

use super::blank_disc::adfs_map_checksum;
use super::dfs_editing::{DiscEditError, next_bcd};
use crate::portability::random::random_u16;

/// An ADFS disc (S, M or L, the old map): the free space map in sectors 0 and 1, and "Hugo" directories from the root at
/// sector 2. Read, and changed from outside the BBC as ADFS itself would change it.
///
/// `data` is the disc's logical sectors in order, which is how .adf and .adl images hold them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ADFSDisc {
    #[serde(with = "crate::state::data::bytes")]
    data: Vec<u8>,
    total_sectors: usize,
    /// The free spaces, by start sector.
    free: Vec<FreeSpace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FreeSpace {
    start: usize,
    length: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ADFSEntry {
    pub name: String,
    pub load_address: u32,
    pub execution_address: u32,
    pub length: usize,
    pub start_sector: usize,
    /// The access bits, R W L D E from bit 0 up, as the top bits of the name's first five characters hold them.
    pub attributes: u8,
    pub sequence: u8,
}

impl ADFSEntry {
    pub fn id(&self) -> String {
        self.name.to_uppercase()
    }
    pub fn is_directory(&self) -> bool {
        self.attributes & attribute::DIRECTORY != 0
    }
    pub fn locked(&self) -> bool {
        self.attributes & attribute::LOCKED != 0
    }
}

pub mod attribute {
    pub const READ: u8 = 1;
    pub const WRITE: u8 = 2;
    pub const LOCKED: u8 = 4;
    pub const DIRECTORY: u8 = 8;
    pub const EXECUTE_ONLY: u8 = 16;
    /// What SAVE gives a file: WR.
    pub const FILE: u8 = READ | WRITE;
    /// What *CDIR gives a directory: DLR.
    pub const NEW_DIRECTORY: u8 = DIRECTORY | LOCKED | READ;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ADFSDirectory {
    pub sector: usize,
    pub name: String,
    pub title: String,
    pub parent: usize,
    pub sequence: u8,
    pub entries: Vec<ADFSEntry>,
}

/// The image isn't an ADFS disc's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotADFS;

impl fmt::Display for NotADFS {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("not an ADFS disc")
    }
}

const HUGO: &[u8] = b"Hugo";

impl ADFSDisc {
    pub const SECTOR_SIZE: usize = 256;
    pub const ROOT_SECTOR: usize = 2;
    const DIRECTORY_SECTORS: usize = 5;
    const DIRECTORY_SIZE: usize = Self::DIRECTORY_SECTORS * Self::SECTOR_SIZE;
    pub const MAX_ENTRIES: usize = 47;
    pub const MAX_NAME_LENGTH: usize = 10;
    pub const MAX_TITLE_LENGTH: usize = 19;
    const MAX_FREE_SPACES: usize = 82;

    pub fn new(image: &[u8]) -> Result<Self, NotADFS> {
        if image.len() < 7 * Self::SECTOR_SIZE
            || adfs_map_checksum(&image[..0xFF]) != image[0xFF]
            || adfs_map_checksum(&image[0x100..0x1FF]) != image[0x1FF]
            || &image[0x201..0x205] != HUGO
        {
            return Err(NotADFS);
        }
        let total_sectors = get24(image, 0xFC);
        let count = (image[0x1FE] as usize / 3).min(Self::MAX_FREE_SPACES);
        let free =
            (0..count).map(|i| FreeSpace { start: get24(image, i * 3), length: get24(image, 0x100 + i * 3) }).collect();
        let mut data = image.to_vec();
        let size = total_sectors * Self::SECTOR_SIZE;
        if data.len() < size {
            data.resize(size, 0);
        }
        Ok(ADFSDisc { data, total_sectors, free })
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn total_sectors(&self) -> usize {
        self.total_sectors
    }

    pub fn free_sectors(&self) -> usize {
        self.free.iter().map(|space| space.length).sum()
    }

    /// *OPT 4: 0 none, 1 *LOAD, 2 *RUN, 3 *EXEC !BOOT.
    pub fn boot_option(&self) -> i64 {
        (self.data[0x1FD] & 3) as i64
    }

    pub fn set_boot_option(&mut self, option: i64) {
        self.data[0x1FD] = option as u8 & 3;
        self.write_map();
    }

    /// The root directory's title, which *CAT shows as the disc's.
    pub fn title(&self) -> String {
        self.directory(Self::ROOT_SECTOR).map(|root| root.title).unwrap_or_default()
    }

    pub fn set_title(&mut self, title: &str) {
        let base = Self::ROOT_SECTOR * Self::SECTOR_SIZE;
        self.put_text(title, base + 0x4D9, Self::MAX_TITLE_LENGTH);
        self.count_sequence(base);
    }

    // Reading

    pub fn directory(&self, sector: usize) -> Result<ADFSDirectory, DiscEditError> {
        let base = sector * Self::SECTOR_SIZE;
        if sector < Self::ROOT_SECTOR
            || base + Self::DIRECTORY_SIZE > self.data.len()
            || &self.data[base + 1..base + 5] != HUGO
        {
            return Err(DiscEditError::NotFormatted);
        }
        let entries = self.data[base + 5..]
            .as_chunks::<26>()
            .0
            .iter()
            .take(Self::MAX_ENTRIES)
            .take_while(|e| e[0] != 0)
            .map(|e| ADFSEntry {
                name: text(&e[..Self::MAX_NAME_LENGTH]),
                load_address: get32(e, 10),
                execution_address: get32(e, 14),
                length: get32(e, 18) as usize,
                start_sector: get24(e, 22),
                attributes: (0..5).filter(|&bit| e[bit] & 0x80 != 0).fold(0, |bits, bit| bits | 1 << bit),
                sequence: e[25],
            })
            .collect();
        Ok(ADFSDirectory {
            sector,
            name: text(&self.data[base + 0x4CC..][..Self::MAX_NAME_LENGTH]),
            title: text(&self.data[base + 0x4D9..][..Self::MAX_TITLE_LENGTH]),
            parent: get24(&self.data, base + 0x4D6),
            sequence: self.data[base],
            entries,
        })
    }

    pub fn contents(&self, entry: &ADFSEntry) -> Vec<u8> {
        let start = entry.start_sector * Self::SECTOR_SIZE;
        let end = (start + entry.length).min(self.data.len());
        if start < end { self.data[start..end].to_vec() } else { Vec::new() }
    }

    /// Whether ADFS accepts `name` for a file or directory.
    pub fn is_valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.chars().count() <= Self::MAX_NAME_LENGTH
            && name.chars().all(|c| c > ' ' && c < '\x7F' && !" .:*#$&@^%\\|\"".contains(c))
    }

    // Changing

    /// Saves a file in the directory at `directory_sector`, replacing an unlocked file of the same name.
    pub fn save(
        &mut self,
        directory_sector: usize,
        name: &str,
        load_address: u32,
        execution_address: u32,
        contents: &[u8],
        locked: bool,
    ) -> Result<(), DiscEditError> {
        if !Self::is_valid_name(name) {
            return Err(DiscEditError::BadName(name.to_string()));
        }
        let mut disc = self.clone();
        let mut dir = disc.directory(directory_sector)?;
        if let Some(existing) = dir.position(name) {
            let old = dir.entries.remove(existing);
            if old.is_directory() {
                return Err(DiscEditError::FileExists(name.to_string()));
            }
            if old.locked() {
                return Err(DiscEditError::Locked(name.to_string()));
            }
            disc.release(&old)?;
        }
        if dir.entries.len() >= Self::MAX_ENTRIES {
            return Err(DiscEditError::CatalogueFull);
        }
        let start = disc.allocate(contents.len().div_ceil(Self::SECTOR_SIZE))?;
        disc.put(contents, start * Self::SECTOR_SIZE)?;
        dir.entries.push(ADFSEntry {
            name: name.to_string(),
            load_address,
            execution_address,
            length: contents.len(),
            start_sector: start,
            attributes: attribute::FILE | if locked { attribute::LOCKED } else { 0 },
            sequence: 0,
        });
        disc.write(&dir);
        *self = disc;
        Ok(())
    }

    /// Makes an empty directory, as *CDIR does.
    pub fn create_directory(&mut self, directory_sector: usize, name: &str) -> Result<(), DiscEditError> {
        if !Self::is_valid_name(name) {
            return Err(DiscEditError::BadName(name.to_string()));
        }
        let mut disc = self.clone();
        let mut dir = disc.directory(directory_sector)?;
        if dir.position(name).is_some() {
            return Err(DiscEditError::FileExists(name.to_string()));
        }
        if dir.entries.len() >= Self::MAX_ENTRIES {
            return Err(DiscEditError::CatalogueFull);
        }
        let start = disc.allocate(Self::DIRECTORY_SECTORS)?;
        let base = start * Self::SECTOR_SIZE;
        disc.put(&[0; Self::DIRECTORY_SIZE], base)?;
        disc.put(HUGO, base + 1)?;
        disc.put(HUGO, base + 0x4FB)?;
        disc.put_text(name, base + 0x4CC, Self::MAX_NAME_LENGTH);
        disc.put_text(name, base + 0x4D9, Self::MAX_TITLE_LENGTH);
        put24(&mut disc.data, directory_sector, base + 0x4D6);
        dir.entries.push(ADFSEntry {
            name: name.to_string(),
            load_address: 0,
            execution_address: 0,
            length: Self::DIRECTORY_SIZE,
            start_sector: start,
            attributes: attribute::NEW_DIRECTORY,
            sequence: 0,
        });
        disc.write(&dir);
        *self = disc;
        Ok(())
    }

    /// Deletes a file, or an empty directory.
    pub fn delete(&mut self, entry: &ADFSEntry, directory_sector: usize) -> Result<(), DiscEditError> {
        let mut disc = self.clone();
        let mut dir = disc.directory(directory_sector)?;
        let found = dir.entries.remove(dir.find(entry)?);
        if found.locked() {
            return Err(DiscEditError::Locked(found.name));
        }
        if found.is_directory() && !disc.directory(found.start_sector)?.entries.is_empty() {
            return Err(DiscEditError::DirectoryNotEmpty(found.name));
        }
        disc.release(&found)?;
        disc.write(&dir);
        *self = disc;
        Ok(())
    }

    pub fn rename(&mut self, entry: &ADFSEntry, directory_sector: usize, name: &str) -> Result<(), DiscEditError> {
        if !Self::is_valid_name(name) {
            return Err(DiscEditError::BadName(name.to_string()));
        }
        let mut dir = self.directory(directory_sector)?;
        let i = dir.find(entry)?;
        if dir.entries.iter().any(|e| e.id() == name.to_uppercase() && e.id() != entry.id()) {
            return Err(DiscEditError::FileExists(name.to_string()));
        }
        dir.entries[i].name = name.to_string();
        if dir.entries[i].is_directory() {
            let base = dir.entries[i].start_sector * Self::SECTOR_SIZE;
            if base + Self::DIRECTORY_SIZE > self.data.len() {
                return Err(DiscEditError::NotFormatted);
            }
            self.put_text(name, base + 0x4CC, Self::MAX_NAME_LENGTH);
        }
        self.write(&dir);
        Ok(())
    }

    /// Changes a file's addresses and lock.
    pub fn update(
        &mut self,
        entry: &ADFSEntry,
        directory_sector: usize,
        load_address: u32,
        execution_address: u32,
        locked: bool,
    ) -> Result<(), DiscEditError> {
        let mut dir = self.directory(directory_sector)?;
        let i = dir.find(entry)?;
        let changed = &mut dir.entries[i];
        if !changed.is_directory() {
            changed.load_address = load_address;
            changed.execution_address = execution_address;
        }
        changed.attributes = changed.attributes & !attribute::LOCKED | if locked { attribute::LOCKED } else { 0 };
        self.write(&dir);
        Ok(())
    }

    /// A new disc ID, as a different disc would have: ADFS checks it to know the disc's been changed, and reads the map
    /// again.
    pub fn change_disc_id(&mut self) {
        let id = u16::from_le_bytes([self.data[0x1FB], self.data[0x1FC]]).wrapping_add(random_u16().max(1));
        self.data[0x1FB..0x1FD].copy_from_slice(&id.to_le_bytes());
        self.write_map();
    }

    /// The disc as an image of `total_sectors`.
    pub fn image(&self) -> Vec<u8> {
        self.data[..self.total_sectors * Self::SECTOR_SIZE].to_vec()
    }

    // Free space

    /// Takes `count` sectors from the first free space big enough.
    fn allocate(&mut self, count: usize) -> Result<usize, DiscEditError> {
        if count == 0 {
            return Ok(self.free.first().map_or(self.total_sectors, |space| space.start));
        }
        let i = self.free.iter().position(|space| space.length >= count).ok_or(DiscEditError::DiscFull)?;
        let space = &mut self.free[i];
        let start = space.start;
        if space.length == count {
            self.free.remove(i);
        } else {
            *space = FreeSpace { start: start + count, length: space.length - count };
        }
        self.write_map();
        Ok(start)
    }

    /// Gives an entry's sectors back, joining them to free spaces either side.
    fn release(&mut self, entry: &ADFSEntry) -> Result<(), DiscEditError> {
        let count = entry.length.div_ceil(Self::SECTOR_SIZE);
        if count == 0 {
            return Ok(());
        }
        let mut spaces = self.free.clone();
        spaces.push(FreeSpace { start: entry.start_sector, length: count });
        spaces.sort_by_key(|space| space.start);
        let mut merged: Vec<FreeSpace> = Vec::new();
        for space in spaces {
            match merged.last_mut() {
                Some(last) if last.start + last.length == space.start => last.length += space.length,
                _ => merged.push(space),
            }
        }
        if merged.len() > Self::MAX_FREE_SPACES {
            return Err(DiscEditError::DiscFull);
        }
        self.free = merged;
        self.write_map();
        Ok(())
    }

    fn write_map(&mut self) {
        for i in 0..Self::MAX_FREE_SPACES {
            let space = self.free.get(i).copied().unwrap_or(FreeSpace { start: 0, length: 0 });
            put24(&mut self.data, space.start, i * 3);
            put24(&mut self.data, space.length, 0x100 + i * 3);
        }
        self.data[0x1FE] = (self.free.len() * 3) as u8;
        self.data[0xFF] = adfs_map_checksum(&self.data[..0xFF]);
        self.data[0x1FF] = adfs_map_checksum(&self.data[0x100..0x1FF]);
    }

    // Directories

    /// Writes a directory's entries back, sorted by name as ADFS keeps them, and counts its sequence number on (new and
    /// changed entries take the new one).
    fn write(&mut self, dir: &ADFSDirectory) {
        let base = dir.sector * Self::SECTOR_SIZE;
        let sequence = self.count_sequence(base);
        let old = self.directory(dir.sector).map(|old| old.entries).unwrap_or_default();
        let mut entries: Vec<&ADFSEntry> = dir.entries.iter().collect();
        entries.sort_by_key(|entry| entry.id());
        for i in 0..Self::MAX_ENTRIES {
            let e = base + 5 + i * 26;
            let Some(&entry) = entries.get(i) else {
                self.data[e] = 0;
                continue;
            };
            self.put_text(&entry.name, e, Self::MAX_NAME_LENGTH);
            for bit in 0..5 {
                if entry.attributes & 1 << bit != 0 {
                    self.data[e + bit] |= 0x80;
                }
            }
            self.data[e + 10..e + 14].copy_from_slice(&entry.load_address.to_le_bytes());
            self.data[e + 14..e + 18].copy_from_slice(&entry.execution_address.to_le_bytes());
            self.data[e + 18..e + 22].copy_from_slice(&(entry.length as u32).to_le_bytes());
            put24(&mut self.data, entry.start_sector, e + 22);
            self.data[e + 25] = if old.contains(entry) { entry.sequence } else { sequence };
        }
    }

    /// Counts a directory's sequence number on (in BCD), in both copies.
    fn count_sequence(&mut self, base: usize) -> u8 {
        let sequence = next_bcd(self.data[base]);
        self.data[base] = sequence;
        self.data[base + 0x4FA] = sequence;
        sequence
    }

    // Bytes

    /// Puts bytes on the disc, where the map says there's room. (A bad map can say so past the end.)
    fn put(&mut self, bytes: &[u8], offset: usize) -> Result<(), DiscEditError> {
        if bytes.is_empty() {
            return Ok(());
        }
        let place = self.data.get_mut(offset..offset + bytes.len()).ok_or(DiscEditError::DiscFull)?;
        place.copy_from_slice(bytes);
        Ok(())
    }

    /// Text padded as ADFS pads it: a CR after, if there's room, then NULs.
    fn put_text(&mut self, text: &str, offset: usize, length: usize) {
        let place = &mut self.data[offset..offset + length];
        place.fill(0);
        let count = text.len().min(length);
        place[..count].copy_from_slice(&text.as_bytes()[..count]);
        if count < length {
            place[count] = 0x0D;
        }
    }
}

impl ADFSDirectory {
    fn position(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id() == name.to_uppercase())
    }

    fn find(&self, entry: &ADFSEntry) -> Result<usize, DiscEditError> {
        self.position(&entry.name).ok_or_else(|| DiscEditError::NotFound(entry.name.clone()))
    }
}

fn get24(data: &[u8], offset: usize) -> usize {
    data[offset] as usize | (data[offset + 1] as usize) << 8 | (data[offset + 2] as usize) << 16
}

fn get32(data: &[u8], offset: usize) -> u32 {
    get24(data, offset) as u32 | (data[offset + 3] as u32) << 24
}

fn put24(data: &mut [u8], value: usize, offset: usize) {
    data[offset..offset + 3].copy_from_slice(&(value as u32).to_le_bytes()[..3]);
}

/// Text up to a CR or NUL, without the attribute bits.
fn text(bytes: &[u8]) -> String {
    bytes.iter().map(|&c| c & 0x7F).take_while(|&c| c >= 0x20).map(char::from).collect()
}
