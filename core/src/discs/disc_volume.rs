use std::fmt;

use serde::{Deserialize, Serialize};

use super::adfs_disc::{ADFSDisc, ADFSEntry, attribute};
use super::dfs_disc::{DFSDisc, DFSFile};
use super::dfs_editing::DiscEditError;
use super::disc::{Disc, ImageFormat};

/// A disc's files, as its filing system keeps them: DFS (one side, or two, which the BBC calls drives 0 and 2) or ADFS.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiscVolume {
    Dfs(Vec<DFSDisc>),
    Adfs(ADFSDisc),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// Neither DFS nor ADFS (a DOS disc, or unformatted).
    Unrecognised,
    /// Holds sectors a disc image can't, so changing it would lose them.
    Protected,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            ReadError::Unrecognised => "The disc isn’t formatted for DFS or ADFS.",
            ReadError::Protected => "The disc has copy protection, which changing its files here would lose.",
        })
    }
}

/// Where files are: a DFS side (0, or 1 for the BBC's drive 2/3), or an ADFS directory (by sector; the root is 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Location {
    pub side: usize,
    pub directory: usize,
}

impl Default for Location {
    fn default() -> Self {
        Location { side: 0, directory: ADFSDisc::ROOT_SECTOR }
    }
}

/// A file, or an ADFS directory.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The name as *CAT shows it: DFS's with its directory unless that's "$" ("ELITE", "W.DATA").
    pub name: String,
    /// DFS's "$.ELITE"; ADFS's name.
    pub full_name: String,
    pub load_address: u32,
    pub execution_address: u32,
    pub length: usize,
    pub locked: bool,
    pub is_directory: bool,
    /// ADFS's access letters ("WR", "DLR"); DFS's "L" if locked.
    pub access: String,
    pub start_sector: usize,
}

impl Item {
    pub fn id(&self) -> String {
        self.full_name.to_uppercase()
    }
}

/// How to save a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attributes {
    pub load_address: u32,
    pub execution_address: u32,
    pub locked: bool,
}

impl DiscVolume {
    /// What the disc holds, read from its sectors.
    pub fn new(disc: &Disc) -> Result<Self, ReadError> {
        let adfs = if disc.is_double_sided() { ImageFormat::Adl } else { ImageFormat::Adf };
        if let Some(adfs) = disc.to_image(adfs).ok().and_then(|image| ADFSDisc::new(&image).ok()) {
            return Ok(DiscVolume::Adfs(adfs));
        }
        if !disc.ssd_shortfalls().is_empty() {
            // Protected, or not FM at all (DOS discs, say).
            let is_dfs =
                disc.tracks_used() > 0 && disc.to_ssd_or_dsd(true).is_ok_and(|image| DFSDisc::new(image).is_ok());
            return Err(if is_dfs { ReadError::Protected } else { ReadError::Unrecognised });
        }
        let image = disc.to_ssd_or_dsd(false).map_err(|_| ReadError::Unrecognised)?;
        match DFSDisc::sides(&image, disc.is_double_sided()) {
            Ok(sides) if sides.first().is_some_and(|side| side.sector_count() > 2) => Ok(DiscVolume::Dfs(sides)),
            _ => Err(ReadError::Unrecognised),
        }
    }

    /// The image file format that holds it.
    pub fn format(&self) -> ImageFormat {
        match self {
            DiscVolume::Dfs(sides) if sides.len() == 2 => ImageFormat::Dsd,
            DiscVolume::Dfs(_) => ImageFormat::Ssd,
            DiscVolume::Adfs(disc) if disc.total_sectors() > 80 * 16 => ImageFormat::Adl,
            DiscVolume::Adfs(_) => ImageFormat::Adf,
        }
    }

    pub fn image(&self) -> Vec<u8> {
        match self {
            DiscVolume::Dfs(sides) => DFSDisc::image_of_sides(sides),
            DiscVolume::Adfs(disc) => disc.image(),
        }
    }

    // Files, for both filing systems

    pub fn is_adfs(&self) -> bool {
        matches!(self, DiscVolume::Adfs(_))
    }

    pub fn side_count(&self) -> usize {
        match self {
            DiscVolume::Dfs(sides) => sides.len(),
            DiscVolume::Adfs(_) => 1,
        }
    }

    pub fn items(&self, location: Location) -> Result<Vec<Item>, DiscEditError> {
        Ok(match self {
            DiscVolume::Dfs(sides) => {
                sides.get(location.side).map(|side| side.files.iter().map(Item::from).collect()).unwrap_or_default()
            }
            DiscVolume::Adfs(disc) => disc.directory(location.directory)?.entries.iter().map(Item::from).collect(),
        })
    }

    pub fn contents(&self, item: &Item, location: Location) -> Vec<u8> {
        match self {
            DiscVolume::Dfs(sides) => sides
                .get(location.side)
                .and_then(|side| Some(side.contents(side.file_named(&item.full_name)?)))
                .unwrap_or_default(),
            DiscVolume::Adfs(disc) => {
                find_entry(disc, item, location).map(|entry| disc.contents(&entry)).unwrap_or_default()
            }
        }
    }

    /// The title: the DFS side's, or the ADFS root directory's.
    pub fn title(&self, side: usize) -> String {
        match self {
            DiscVolume::Dfs(sides) => sides.get(side).map(|side| side.title().to_string()).unwrap_or_default(),
            DiscVolume::Adfs(disc) => disc.title(),
        }
    }

    pub fn boot_option(&self, side: usize) -> i64 {
        match self {
            DiscVolume::Dfs(sides) => sides.get(side).map_or(0, DFSDisc::boot_option),
            DiscVolume::Adfs(disc) => disc.boot_option(),
        }
    }

    pub fn free_sectors(&self, side: usize) -> usize {
        match self {
            DiscVolume::Dfs(sides) => sides.get(side).map_or(0, DFSDisc::free_sectors),
            DiscVolume::Adfs(disc) => disc.free_sectors(),
        }
    }

    pub fn max_name_length(&self) -> usize {
        if self.is_adfs() { ADFSDisc::MAX_NAME_LENGTH } else { DFSDisc::MAX_NAME_LENGTH }
    }
    pub fn max_title_length(&self) -> usize {
        if self.is_adfs() { ADFSDisc::MAX_TITLE_LENGTH } else { 12 }
    }

    pub fn set_title(&mut self, title: &str, side: usize) {
        let title: String = title.chars().take(self.max_title_length()).collect();
        match self {
            DiscVolume::Dfs(sides) => {
                if let Some(side) = sides.get_mut(side) {
                    side.set_title(&title);
                }
            }
            DiscVolume::Adfs(disc) => disc.set_title(&title),
        }
    }

    pub fn set_boot_option(&mut self, option: i64, side: usize) {
        match self {
            DiscVolume::Dfs(sides) => {
                if let Some(side) = sides.get_mut(side) {
                    side.set_boot_option(option);
                }
            }
            DiscVolume::Adfs(disc) => disc.set_boot_option(option),
        }
    }

    /// Splits a DFS name into its directory ("$" if none) and name.
    pub fn dfs_name_parts(name: &str) -> (char, &str) {
        let mut chars = name.chars();
        match (chars.next(), chars.next()) {
            (Some(directory), Some('.')) if directory != '.' => (directory, chars.as_str()),
            _ => ('$', name),
        }
    }

    /// Saves a file (DFS names may have a directory: "W.DATA").
    pub fn save(
        &mut self,
        location: Location,
        name: &str,
        attributes: &Attributes,
        contents: &[u8],
    ) -> Result<(), DiscEditError> {
        let &Attributes { load_address, execution_address, locked } = attributes;
        match self {
            DiscVolume::Dfs(sides) => {
                let side = sides.get_mut(location.side).ok_or(DiscEditError::NotFormatted)?;
                let (directory, leaf) = Self::dfs_name_parts(name);
                side.save(directory, leaf, load_address, execution_address, contents, locked)
            }
            DiscVolume::Adfs(disc) => {
                disc.save(location.directory, name, load_address, execution_address, contents, locked)
            }
        }
    }

    pub fn create_directory(&mut self, location: Location, name: &str) -> Result<(), DiscEditError> {
        match self {
            DiscVolume::Dfs(_) => Err(DiscEditError::BadName(name.to_string())),
            DiscVolume::Adfs(disc) => disc.create_directory(location.directory, name),
        }
    }

    pub fn delete(&mut self, item: &Item, location: Location) -> Result<(), DiscEditError> {
        match self {
            DiscVolume::Dfs(sides) => {
                let (side, file) = find_file(sides, item, location)?;
                side.delete(&file)
            }
            DiscVolume::Adfs(disc) => {
                let entry = find_entry(disc, item, location)?;
                disc.delete(&entry, location.directory)
            }
        }
    }

    /// Renames an item (a DFS name without a directory goes in "$").
    pub fn rename(&mut self, item: &Item, location: Location, name: &str) -> Result<(), DiscEditError> {
        match self {
            DiscVolume::Dfs(sides) => {
                let (side, file) = find_file(sides, item, location)?;
                let (directory, leaf) = Self::dfs_name_parts(name);
                side.rename(&file, directory, leaf)
            }
            DiscVolume::Adfs(disc) => {
                let entry = find_entry(disc, item, location)?;
                disc.rename(&entry, location.directory, name)
            }
        }
    }

    pub fn update(&mut self, item: &Item, location: Location, attributes: &Attributes) -> Result<(), DiscEditError> {
        let &Attributes { load_address, execution_address, locked } = attributes;
        match self {
            DiscVolume::Dfs(sides) => {
                let (side, file) = find_file(sides, item, location)?;
                side.update(&file, load_address, execution_address, locked)
            }
            DiscVolume::Adfs(disc) => {
                let entry = find_entry(disc, item, location)?;
                disc.update(&entry, location.directory, load_address, execution_address, locked)
            }
        }
    }
}

fn find_file<'a>(
    sides: &'a mut [DFSDisc],
    item: &Item,
    location: Location,
) -> Result<(&'a mut DFSDisc, DFSFile), DiscEditError> {
    let not_found = || DiscEditError::NotFound(item.name.clone());
    let side = sides.get_mut(location.side).ok_or_else(not_found)?;
    let file = side.file_named(&item.full_name).ok_or_else(not_found)?.clone();
    Ok((side, file))
}

fn find_entry(disc: &ADFSDisc, item: &Item, location: Location) -> Result<ADFSEntry, DiscEditError> {
    let entries = disc.directory(location.directory)?.entries;
    entries.into_iter().find(|entry| entry.id() == item.id()).ok_or_else(|| DiscEditError::NotFound(item.name.clone()))
}

impl From<&DFSFile> for Item {
    fn from(file: &DFSFile) -> Self {
        Item {
            name: if file.directory == '$' { file.name.clone() } else { file.full_name() },
            full_name: file.full_name(),
            load_address: file.load_address,
            execution_address: file.execution_address,
            length: file.length,
            locked: file.locked,
            is_directory: false,
            access: if file.locked { "L" } else { "" }.to_string(),
            start_sector: file.start_sector,
        }
    }
}

impl From<&ADFSEntry> for Item {
    fn from(entry: &ADFSEntry) -> Self {
        // *CAT's order: D L E W R.
        let access = [
            ('D', attribute::DIRECTORY),
            ('L', attribute::LOCKED),
            ('E', attribute::EXECUTE_ONLY),
            ('W', attribute::WRITE),
            ('R', attribute::READ),
        ];
        Item {
            name: entry.name.clone(),
            full_name: entry.name.clone(),
            load_address: entry.load_address,
            execution_address: entry.execution_address,
            length: entry.length,
            locked: entry.locked(),
            is_directory: entry.is_directory(),
            access: access.iter().filter(|(_, bit)| entry.attributes & bit != 0).map(|&(letter, _)| letter).collect(),
            start_sector: entry.start_sector,
        }
    }
}
