use super::dfs_disc::DFSDisc;
use super::disc::ImageFormat;
use crate::portability::random::random_u16;

/// Blank, formatted disc images, as DFS's *FORM and ADFS's FORM utility leave them: an empty catalogue (DFS) or free
/// space map and root directory (ADFS), ready to save to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlankDisc {
    Dfs40,
    Dfs80,
    DfsDoubleSided40,
    DfsDoubleSided80,
    /// ADFS S: 40 tracks, one side.
    AdfsS,
    /// ADFS M: 80 tracks, one side.
    AdfsM,
    /// ADFS L: 80 tracks, both sides.
    AdfsL,
}

const DFS_SECTORS_PER_TRACK: usize = 10;
const DFS_TRACK_SIZE: usize = DFS_SECTORS_PER_TRACK * 256;
const ADFS_SECTORS_PER_TRACK: usize = 16;

impl BlankDisc {
    pub const ALL: [BlankDisc; 7] = [
        BlankDisc::Dfs40,
        BlankDisc::Dfs80,
        BlankDisc::DfsDoubleSided40,
        BlankDisc::DfsDoubleSided80,
        BlankDisc::AdfsS,
        BlankDisc::AdfsM,
        BlankDisc::AdfsL,
    ];

    /// The kind called "dfs40", "dfsDoubleSided80", "adfsL"...
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "dfs40" => BlankDisc::Dfs40,
            "dfs80" => BlankDisc::Dfs80,
            "dfsDoubleSided40" => BlankDisc::DfsDoubleSided40,
            "dfsDoubleSided80" => BlankDisc::DfsDoubleSided80,
            "adfsS" => BlankDisc::AdfsS,
            "adfsM" => BlankDisc::AdfsM,
            "adfsL" => BlankDisc::AdfsL,
            _ => return None,
        })
    }

    pub fn is_adfs(self) -> bool {
        matches!(self, BlankDisc::AdfsS | BlankDisc::AdfsM | BlankDisc::AdfsL)
    }

    pub fn format(self) -> ImageFormat {
        match self {
            BlankDisc::Dfs40 | BlankDisc::Dfs80 => ImageFormat::Ssd,
            BlankDisc::DfsDoubleSided40 | BlankDisc::DfsDoubleSided80 => ImageFormat::Dsd,
            BlankDisc::AdfsS | BlankDisc::AdfsM => ImageFormat::Adf,
            BlankDisc::AdfsL => ImageFormat::Adl,
        }
    }

    fn tracks(self) -> usize {
        match self {
            BlankDisc::Dfs40 | BlankDisc::DfsDoubleSided40 | BlankDisc::AdfsS => 40,
            _ => 80,
        }
    }

    fn sides(self) -> usize {
        match self {
            BlankDisc::DfsDoubleSided40 | BlankDisc::DfsDoubleSided80 | BlankDisc::AdfsL => 2,
            _ => 1,
        }
    }

    /// The longest title the format holds: DFS's 12 characters, or an ADFS directory title's 19.
    pub fn max_title_length(self) -> usize {
        if self.is_adfs() { 19 } else { 12 }
    }

    /// The formatted image, with `title` (cut to fit) on each DFS side, or as the ADFS root directory's title.
    pub fn image(self, title: &str) -> Vec<u8> {
        let title: Vec<u8> = title
            .chars()
            .filter(|c| (' '..'\x7F').contains(c))
            .take(self.max_title_length())
            .map(|c| c as u8)
            .collect();
        if self.is_adfs() {
            return adfs_image(self.tracks() * self.sides() * ADFS_SECTORS_PER_TRACK, &title);
        }
        let mut image = vec![0; self.tracks() * self.sides() * DFS_TRACK_SIZE];
        // A .dsd interleaves the sides by track: side 1's catalogue is track 0's second half.
        for track in image.chunks_mut(DFS_TRACK_SIZE).take(self.sides()) {
            let catalogue = dfs_catalogue(self.tracks() * DFS_SECTORS_PER_TRACK, &title);
            track[..catalogue.len()].copy_from_slice(&catalogue);
        }
        image
    }
}

/// Sectors 0 and 1 of an empty DFS side.
fn dfs_catalogue(sectors: usize, title: &[u8]) -> [u8; 2 * DFSDisc::SECTOR_SIZE] {
    let mut catalogue = [0; 2 * DFSDisc::SECTOR_SIZE];
    // The title's first 8 characters, then its last 4 in sector 1.
    for (i, &c) in title.iter().enumerate() {
        catalogue[if i < 8 { i } else { 0x100 + i - 8 }] = c;
    }
    // 0x104: the write cycle; 0x105: no files; 0x106: boot option 0 and the sector count's top bits.
    catalogue[0x106] = (sectors >> 8) as u8 & 3;
    catalogue[0x107] = sectors as u8;
    catalogue
}

/// An empty ADFS (old map) disc: the free space map in sectors 0 and 1, the root directory in 2 to 6, and everything after
/// it free.
fn adfs_image(sectors: usize, title: &[u8]) -> Vec<u8> {
    const ROOT_SECTOR: usize = 2;
    const ROOT_SECTORS: usize = 5;
    const FIRST_FREE: usize = ROOT_SECTOR + ROOT_SECTORS;
    let mut image = vec![0; sectors * 256];
    let mut put = |bytes: &[u8], offset: usize| image[offset..offset + bytes.len()].copy_from_slice(bytes);
    let low24 = |value: usize| [value as u8, (value >> 8) as u8, (value >> 16) as u8];
    // One free space: its start in sector 0, its length in sector 1.
    put(&low24(FIRST_FREE), 0);
    put(&low24(sectors - FIRST_FREE), 0x100);
    put(&low24(sectors), 0xFC);
    // The disc ID, for spotting a changed disc.
    put(&random_u16().to_le_bytes(), 0x1FB);
    // 0x1FD: boot option 0. 0x1FE: the end of the free space list.
    put(&[3], 0x1FE);

    // The root directory, "$": no entries, its own parent.
    let dir = ROOT_SECTOR * 256;
    put(b"Hugo", dir + 1);
    put(b"$", dir + 0x4CC);
    put(&low24(ROOT_SECTOR), dir + 0x4D6);
    let title = if title.is_empty() { b"$" } else { title };
    put(title, dir + 0x4D9);
    if title.len() < 19 {
        put(&[0x0D], dir + 0x4D9 + title.len());
    }
    put(b"Hugo", dir + 0x4FB);

    image[0xFF] = adfs_map_checksum(&image[..0xFF]);
    image[0x1FF] = adfs_map_checksum(&image[0x100..0x1FF]);
    image
}

/// The ADFS old map's check byte for a sector, its last: its other 255 bytes summed from the end, with each carry added
/// back in, as ADFS checks them.
pub(super) fn adfs_map_checksum(sector: &[u8]) -> u8 {
    let mut total = 255;
    for &byte in sector[..255].iter().rev() {
        if total > 255 {
            total = (total + 1) & 0xFF;
        }
        total += byte as u32;
    }
    total as u8
}
