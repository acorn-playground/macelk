//! A floppy disc surface: per side and track, the flux pulses on a 2us grid.
//!
//! A port of jsbeeb's disc.js (Matt Godbolt et al., GPLv3), itself translated from beebjit by Chris Evans.
//!
//! Each track is a list of 32-bit words, read MSB first, one bit per 2us; a 1 is a flux reversal. A standard track is
//! 3125 words (200ms at 300rpm), so one word is one FM byte (clock and data bits interleaved) or two MFM bytes.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, LazyLock};

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::portability::paths;
use crate::state::Data;

/// IBM floppy format constants and FM/MFM/CRC helpers.
pub mod ibm {
    pub const BYTES_PER_TRACK: usize = 3125;
    pub const TRACKS_PER_DISC: usize = 84;
    pub const MARK_CLOCK_PATTERN: u8 = 0xC7;
    pub const ID_MARK_DATA_PATTERN: u8 = 0xFE;
    pub const DATA_MARK_DATA_PATTERN: u8 = 0xFB;
    pub const DELETED_DATA_MARK_DATA_PATTERN: u8 = 0xF8;
    pub const MFM_A1_SYNC: u32 = 0x4489;
    /// The index mark's sync.
    pub const MFM_C2_SYNC: u32 = 0x5224;
    pub const STD_SYNC_00S: usize = 6;
    pub const STD_GAP1_FFS: usize = 16;
    pub const STD_GAP2_FFS: usize = 11;
    pub const STD_10_SECTOR_GAP3_FFS: usize = 21;

    /// MFM starts with 3x 0xA1 sync bytes added.
    pub fn crc_init(mfm: bool) -> u16 {
        if mfm { 0xCDB4 } else { 0xFFFF }
    }

    pub fn crc_add(mut crc: u16, mut byte: u8) -> u16 {
        for _ in 0..8 {
            let test = (crc & 0x8000) ^ ((byte as u16 & 0x80) << 8);
            crc <<= 1;
            if test != 0 {
                crc ^= 0x1021;
            }
            byte <<= 1;
        }
        crc
    }

    pub fn crc_add_all(crc: u16, bytes: &[u8]) -> u16 {
        bytes.iter().fold(crc, |crc, byte| crc_add(crc, *byte))
    }

    pub fn fm_to_2us_pulses(clocks: u8, data: u8) -> u32 {
        let mut pulses = 0;
        for bit in (0..8).rev() {
            pulses <<= 4;
            if clocks >> bit & 1 != 0 {
                pulses |= 0x08;
            }
            if data >> bit & 1 != 0 {
                pulses |= 0x02;
            }
        }
        pulses
    }

    pub struct FM {
        pub clocks: u8,
        pub data: u8,
        /// Set for pulses off the 4us FM grid.
        pub iffy: bool,
    }

    pub fn fm_from_2us_pulses(mut pulses: u32) -> FM {
        let iffy = pulses & 0x5555_5555 != 0;
        let (mut clocks, mut data) = (0, 0);
        for _ in 0..8 {
            clocks = clocks << 1 | (pulses >> 31) as u8;
            data = data << 1 | (pulses >> 29 & 1) as u8;
            pulses <<= 4;
        }
        FM { clocks, data, iffy }
    }

    /// Returns the last bit, and 16 pulses in the low half.
    pub fn mfm_to_2us_pulses(mut last_bit: bool, data: u8) -> (bool, u32) {
        let mut pulses = 0;
        for i in (0..8).rev() {
            let bit = data >> i & 1 != 0;
            pulses = pulses << 2 & 0xFFFF;
            if bit {
                pulses |= 1;
            } else if !last_bit {
                pulses |= 2;
            }
            last_bit = bit;
        }
        (last_bit, pulses)
    }

    /// Decodes the low 16 pulses.
    pub fn mfm_from_2us_pulses(mut pulses: u32) -> u8 {
        let mut byte = 0;
        for _ in 0..8 {
            byte = byte << 1 | (pulses & 0xC000 == 0x4000) as u8;
            pulses = pulses << 2 & 0xFFFF;
        }
        byte
    }
}

/// (Copies share the pulses until one's written to.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pulses: Arc<Vec<u32>>,
    length: usize,
}

impl Track {
    /// Room for longer-than-standard tracks.
    pub const CAPACITY: usize = ibm::BYTES_PER_TRACK * 2;

    /// A track with no flux at all.
    fn blank() -> Self {
        static BLANK: LazyLock<Track> =
            LazyLock::new(|| Track { pulses: Arc::new(vec![0; Track::CAPACITY]), length: ibm::BYTES_PER_TRACK });
        BLANK.clone()
    }
}

/// Saved as the length and the pulse words, little endian, less any trailing zeros: a blank track is a few bytes, a
/// standard one 12.5KB.
#[derive(Serialize, Deserialize)]
struct SavedTrack {
    length: i64,
    pulses: Data,
}

impl Serialize for Track {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let used = self.pulses.iter().rposition(|p| *p != 0).map_or(0, |last| last + 1);
        let pulses = Data(self.pulses[..used].iter().flat_map(|p| p.to_le_bytes()).collect());
        SavedTrack { length: self.length as i64, pulses }.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Track {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = SavedTrack::deserialize(deserializer)?;
        let (words, rest) = saved.pulses.as_chunks();
        let length = saved.length as usize;
        if !(1..=Self::CAPACITY).contains(&length) || !rest.is_empty() || words.len() > Self::CAPACITY {
            return Err(D::Error::custom("bad track"));
        }
        if words.is_empty() {
            return Ok(Track { length, ..Self::blank() });
        }
        let mut pulses: Vec<u32> = words.iter().map(|word| u32::from_le_bytes(*word)).collect();
        pulses.resize(Self::CAPACITY, 0);
        Ok(Track { pulses: Arc::new(pulses), length })
    }
}

/// A sector found on a track by its address marks.
#[derive(Clone, Debug)]
pub struct Sector {
    pub is_mfm: bool,
    id_bit_offset: usize,
    data_bit_offset: Option<usize>,
    pub is_deleted: bool,
    /// Track, side, sector, size code.
    pub header: [u8; 4],
    pub has_header_crc_error: bool,
    pub has_data_crc_error: bool,
    pub data: Option<Vec<u8>>,
}

impl Sector {
    pub fn track_number(&self) -> usize {
        self.header[0] as usize
    }
    pub fn sector_number(&self) -> usize {
        self.header[2] as usize
    }
}

impl Track {
    /// Reads `count` FM or MFM bytes starting at a bit offset, wrapping at the index.
    fn read_bytes(&self, bit_offset: usize, count: usize, mfm: bool) -> Vec<u8> {
        let bit = bit_offset & 31;
        let mut index = bit_offset >> 5;
        let mut read_word = || {
            let mut word = self.pulses[index % Self::CAPACITY] << bit;
            index = if index + 1 == self.length { 0 } else { index + 1 };
            if bit > 0 {
                word |= self.pulses[index % Self::CAPACITY] >> (32 - bit);
            }
            word
        };
        let mut word = 0;
        (0..count)
            .map(|i| {
                if mfm {
                    word = if i & 1 == 0 { read_word() } else { word << 16 };
                    ibm::mfm_from_2us_pulses(word >> 16)
                } else {
                    ibm::fm_from_2us_pulses(read_word()).data
                }
            })
            .collect()
    }

    /// Walks the track for ID and data address marks.
    fn find_sector_ids(&self) -> Vec<Sector> {
        // What the mark detector holds at an address mark. FM pins down the high half (the tail of the zero sync run);
        // the low half is the marker byte, decoded separately.
        const FM_SYNC_HI: u64 = 0x8888_8888;
        const MFM_MARKER: u64 = 0xAAAA_4489_4489_4489;
        let mut sectors: Vec<Sector> = Vec::new();
        let mut shift_register = 0u32;
        let mut num_shifts = 0;
        let mut do_mfm_marker_byte = false;
        let mut is_mfm = false;
        let mut word = 0u32;
        let mut detector = 0u64;
        for pulse_index in 0..self.length * 32 {
            if pulse_index & 31 == 0 {
                word = self.pulses[pulse_index >> 5];
            }
            let bit = word >> 31;
            detector = detector << 1 | bit as u64;
            shift_register = shift_register << 1 | bit;
            num_shifts += 1;
            word <<= 1;
            let data_byte = if detector >> 32 == FM_SYNC_HI {
                let fm = ibm::fm_from_2us_pulses(detector as u32);
                if fm.iffy || fm.clocks != ibm::MARK_CLOCK_PATTERN {
                    continue;
                }
                is_mfm = false;
                do_mfm_marker_byte = false;
                fm.data
            } else if detector == MFM_MARKER {
                is_mfm = true;
                do_mfm_marker_byte = true;
                shift_register = 0;
                num_shifts = 0;
                continue;
            } else if do_mfm_marker_byte && num_shifts == 16 {
                do_mfm_marker_byte = false;
                ibm::mfm_from_2us_pulses(shift_register)
            } else {
                continue;
            };
            match data_byte {
                ibm::ID_MARK_DATA_PATTERN => {
                    let bytes = self.read_bytes(pulse_index + 1, 6, is_mfm);
                    let header = [bytes[0], bytes[1], bytes[2], bytes[3]];
                    let crc = ibm::crc_add_all(ibm::crc_add(ibm::crc_init(is_mfm), ibm::ID_MARK_DATA_PATTERN), &header);
                    sectors.push(Sector {
                        is_mfm,
                        id_bit_offset: pulse_index + 1,
                        data_bit_offset: None,
                        is_deleted: false,
                        header,
                        has_header_crc_error: crc != u16::from_be_bytes([bytes[4], bytes[5]]),
                        has_data_crc_error: false,
                        data: None,
                    });
                    shift_register = 0;
                    num_shifts = 0;
                }
                ibm::DATA_MARK_DATA_PATTERN | ibm::DELETED_DATA_MARK_DATA_PATTERN => {
                    // Data without a header is ignored.
                    if let Some(last) = sectors.last_mut()
                        && last.data_bit_offset.is_none()
                    {
                        last.data_bit_offset = Some(pulse_index + 1);
                        last.is_deleted = data_byte == ibm::DELETED_DATA_MARK_DATA_PATTERN;
                        shift_register = 0;
                        num_shifts = 0;
                    }
                }
                _ => {}
            }
        }
        sectors
    }

    /// Sector IDs with their data, sized by the CRC that fits.
    fn find_sectors(&self) -> Vec<Sector> {
        let mut sectors = self.find_sector_ids();
        for i in 0..sectors.len() {
            let end = sectors.get(i + 1).map_or(self.length * 32, |next| next.id_bit_offset);
            self.read_data(&mut sectors[i], end);
        }
        sectors
    }

    fn read_data(&self, sector: &mut Sector, end: usize) {
        let Some(data_offset) = sector.data_bit_offset else { return };
        let pulses_per_byte = if sector.is_mfm { 16 } else { 32 };
        let marker = if sector.is_deleted { ibm::DELETED_DATA_MARK_DATA_PATTERN } else { ibm::DATA_MARK_DATA_PATTERN };
        // Less the CRC and sync bytes.
        let room = (end / pulses_per_byte) as i64 - (data_offset / pulses_per_byte) as i64 - 5;
        let mut size = match room {
            ..256 => 128,
            256..512 => 256,
            512..1024 => 512,
            1024..2048 => 1024,
            _ => 2048,
        };
        sector.has_data_crc_error = true;
        while size >= 128 {
            let mut bytes = self.read_bytes(data_offset, size + 2, sector.is_mfm);
            let crc = ibm::crc_add_all(ibm::crc_add(ibm::crc_init(sector.is_mfm), marker), &bytes[..size]);
            if crc == u16::from_be_bytes([bytes[size], bytes[size + 1]]) {
                bytes.truncate(size);
                sector.has_data_crc_error = false;
                sector.data = Some(bytes);
                return;
            }
            size >>= 1;
        }
    }
}

/// Writes a track's pulses from the start, as a formatter would.
pub(crate) struct TrackBuilder<'a> {
    pulses: &'a mut [u32],
    index: usize,
    pulses_index: u32,
    last_mfm_bit: bool,
    is_mfm: bool,
    crc: u16,
}

impl TrackBuilder<'_> {
    pub fn reset_crc(&mut self) {
        self.crc = ibm::crc_init(false);
    }

    pub fn append_fm_with_clocks(&mut self, data: u8, clocks: u8) {
        if self.index >= Track::CAPACITY {
            return;
        }
        self.pulses[self.index] = ibm::fm_to_2us_pulses(clocks, data);
        self.index += 1;
        self.is_mfm = false;
        self.crc = ibm::crc_add(self.crc, data);
    }

    pub fn append_fm(&mut self, data: u8, count: usize) {
        for _ in 0..count {
            self.append_fm_with_clocks(data, 0xFF);
        }
    }

    pub fn append_fm_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.append_fm(*byte, 1);
        }
    }

    /// Fills to a standard track length.
    pub fn fill_fm(&mut self, data: u8) {
        self.append_fm(data, ibm::BYTES_PER_TRACK.saturating_sub(self.index));
    }

    pub fn append_crc(&mut self) {
        let crc = self.crc.to_be_bytes();
        if self.is_mfm { self.append_mfm_bytes(&crc) } else { self.append_fm_bytes(&crc) }
    }

    pub fn append_mfm_pulses(&mut self, pulses: u32) {
        if self.index >= Track::CAPACITY {
            return;
        }
        let mask = 0xFFFF << self.pulses_index;
        self.pulses_index = (self.pulses_index + 16) & 31;
        let word = &mut self.pulses[self.index];
        *word = *word & mask | pulses << self.pulses_index;
        if self.pulses_index == 0 {
            self.index += 1;
        }
        self.is_mfm = true;
    }

    pub fn append_mfm(&mut self, data: u8, count: usize) {
        for _ in 0..count {
            let (last_bit, pulses) = ibm::mfm_to_2us_pulses(self.last_mfm_bit, data);
            self.last_mfm_bit = last_bit;
            self.append_mfm_pulses(pulses);
            self.crc = ibm::crc_add(self.crc, data);
        }
    }

    pub fn append_mfm_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.append_mfm(*byte, 1);
        }
    }

    pub fn append_mfm_3x_a1_sync(&mut self) {
        for _ in 0..3 {
            self.append_mfm_pulses(ibm::MFM_A1_SYNC);
            self.crc = ibm::crc_add(self.crc, 0xA1);
        }
    }

    pub fn fill_mfm(&mut self, data: u8) {
        while self.index < ibm::BYTES_PER_TRACK {
            self.append_mfm(data, 1);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscError {
    TooLarge,
    BadSize,
    /// The disc holds sectors an SSD/DSD can't (e.g. copy protection): which, worst first.
    NotDFSImage(Vec<String>),
}

impl fmt::Display for DiscError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DiscError::TooLarge => f.write_str("too large"),
            DiscError::BadSize => f.write_str("bad size"),
            DiscError::NotDFSImage(shortfalls) => write!(f, "not a DFS image: {}", shortfalls.join(", ")),
        }
    }
}

/// How an .ssd/.dsd image's tracks are laid out on the 80-track surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Ask the catalogue whether it's a 40-track disc.
    Auto,
    Contiguous,
    /// A 40-track disc on every other track, read by double stepping.
    Expanded40,
}

/// Disc image file formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageFormat {
    /// DFS, one side.
    Ssd,
    /// DFS, both sides interleaved by track.
    Dsd,
    /// ADFS S or M (one side; also .ads, .adm).
    Adf,
    /// ADFS L (both sides).
    Adl,
    /// The Master 512's 800K DOS format: 80 tracks a side, five 1024-byte sectors (1-5), both sides interleaved by track,
    /// as BeebEm has it.
    Img,
    /// 720K PC DOS: 80 tracks a side, nine 512-byte sectors (1-9), both sides interleaved by track.
    Dos,
}

impl ImageFormat {
    pub const EXTENSIONS: [&'static str; 8] = ["ssd", "dsd", "adf", "ads", "adm", "adl", "img", "dos"];

    /// By the name its first extension gives it: "ssd".
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ssd" => ImageFormat::Ssd,
            "dsd" => ImageFormat::Dsd,
            "adf" => ImageFormat::Adf,
            "adl" => ImageFormat::Adl,
            "img" => ImageFormat::Img,
            "dos" => ImageFormat::Dos,
            _ => return None,
        })
    }

    /// The format a file name's extension says.
    pub fn from_path(path: &str) -> Option<Self> {
        match paths::file_extension(path).to_lowercase().as_str() {
            "ads" | "adm" => Some(ImageFormat::Adf),
            name => Self::named(name),
        }
    }
}

const SSD_SECTOR_SIZE: usize = 256;
const SSD_SECTORS_PER_TRACK: usize = 10;
const SSD_TRACKS: usize = 80;
const SSD_TRACK_SIZE: usize = SSD_SECTOR_SIZE * SSD_SECTORS_PER_TRACK;
/// Acorn's *FORM puts each track's sector 0 three slots after the last track's, leaving room to step and settle.
const SSD_TRACK_SKEW: usize = 3;

/// Everything about the disc: both sides' surfaces and its flags.
///
/// In memory a snapshot shares each track's buffer with the disc (copy on write), so it costs a few KB until the disc is
/// next written, and then a track (25KB) per track written. Encoded, it's the pulse words of each formatted track: about
/// 12.5KB a track, so 1MB for an 80-track single-sided disc, which compresses well (LZFSE takes a mostly empty DFS disc
/// to 14KB); unformatted tracks take a few bytes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", try_from = "SavedDisc")]
pub struct DiscState {
    tracks: Vec<Track>,
    tracks_used: usize,
    is_double_sided: bool,
    #[serde(rename = "is40Track")]
    is_40_track: bool,
    write_protected: bool,
    is_modified: bool,
    dirty_upper: Option<bool>,
    dirty_track: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedDisc {
    tracks: Vec<Track>,
    tracks_used: usize,
    is_double_sided: bool,
    #[serde(rename = "is40Track")]
    is_40_track: bool,
    write_protected: bool,
    is_modified: bool,
    dirty_upper: Option<bool>,
    dirty_track: Option<usize>,
}

impl TryFrom<SavedDisc> for DiscState {
    type Error = &'static str;
    fn try_from(s: SavedDisc) -> Result<Self, &'static str> {
        if s.tracks.len() != 2 * ibm::TRACKS_PER_DISC
            || s.tracks_used > ibm::TRACKS_PER_DISC
            || s.dirty_track.is_some_and(|t| t >= ibm::TRACKS_PER_DISC)
        {
            return Err("bad disc state");
        }
        Ok(DiscState {
            tracks: s.tracks,
            tracks_used: s.tracks_used,
            is_double_sided: s.is_double_sided,
            is_40_track: s.is_40_track,
            write_protected: s.write_protected,
            is_modified: s.is_modified,
            dirty_upper: s.dirty_upper,
            dirty_track: s.dirty_track,
        })
    }
}

/// A disc: both sides' surfaces, which the drive reads and writes pulse by pulse.
#[derive(Clone)]
pub struct Disc {
    tracks: Vec<Track>,
    tracks_used: usize,
    is_double_sided: bool,
    /// The surface holds a 48tpi layout, read by double stepping.
    pub is_40_track: bool,
    /// The write-protect tab.
    pub write_protected: bool,
    is_modified: bool,
    /// The drive has finished writing a track since `take_written`.
    written: bool,

    /// The track being written: side upper, track.
    dirty: Option<(bool, usize)>,
}

impl Default for Disc {
    /// A blank, unformatted disc.
    fn default() -> Self {
        Disc {
            tracks: vec![Track::blank(); 2 * ibm::TRACKS_PER_DISC],
            tracks_used: 0,
            is_double_sided: false,
            is_40_track: false,
            write_protected: false,
            is_modified: false,
            written: false,
            dirty: None,
        }
    }
}

impl Disc {
    pub fn tracks_used(&self) -> usize {
        self.tracks_used
    }
    pub fn is_double_sided(&self) -> bool {
        self.is_double_sided
    }
    /// Set when the drive finishes writing a track.
    pub fn is_modified(&self) -> bool {
        self.is_modified
    }

    /// Whether the drive has finished writing a track since this was last asked. (For a host that keeps the disc's file
    /// up to date.)
    #[inline]
    pub fn take_written(&mut self) -> bool {
        std::mem::take(&mut self.written)
    }

    // State

    pub fn state(&self) -> DiscState {
        DiscState {
            tracks: self.tracks.clone(),
            tracks_used: self.tracks_used,
            is_double_sided: self.is_double_sided,
            is_40_track: self.is_40_track,
            write_protected: self.write_protected,
            is_modified: self.is_modified,
            dirty_upper: self.dirty.map(|d| d.0),
            dirty_track: self.dirty.map(|d| d.1),
        }
    }

    /// Leaves `take_written` as it is.
    pub fn restore(&mut self, state: &DiscState) {
        self.tracks.clone_from(&state.tracks);
        self.tracks_used = state.tracks_used;
        self.is_double_sided = state.is_double_sided;
        self.is_40_track = state.is_40_track;
        self.write_protected = state.write_protected;
        self.is_modified = state.is_modified;
        self.dirty = state.dirty_upper.zip(state.dirty_track);
    }

    /// A disc in a saved state.
    pub fn from_state(state: &DiscState) -> Self {
        let mut disc = Disc::default();
        disc.restore(state);
        disc
    }

    #[inline(always)]
    fn track_index(upper: bool, track: usize) -> usize {
        if upper { ibm::TRACKS_PER_DISC + track } else { track }
    }

    #[inline]
    pub fn track_length(&self, upper: bool, track: usize) -> usize {
        self.tracks[Self::track_index(upper, track)].length
    }

    #[inline]
    pub fn read_pulses(&self, upper: bool, track: usize, position: usize) -> u32 {
        self.tracks[Self::track_index(upper, track)].pulses[position]
    }

    pub fn write_pulses(&mut self, upper: bool, track: usize, position: usize, pulses: u32) {
        let surface = &mut self.tracks[Self::track_index(upper, track)];
        if position < surface.length {
            self.dirty = Some((upper, track));
            Arc::make_mut(&mut surface.pulses)[position] = pulses;
        }
    }

    /// Ends the current track write; returns the track written (side upper, track), if any.
    pub fn flush_writes(&mut self) -> Option<(bool, usize)> {
        let (upper, track) = self.dirty.take()?;
        self.track_written(upper, track);
        Some((upper, track))
    }

    /// Leaves a track with no flux at all, as an erase head does.
    pub fn erase_track(&mut self, upper: bool, track: usize) {
        self.tracks[Self::track_index(upper, track)] = Track::blank();
        self.track_written(upper, track);
    }

    fn track_written(&mut self, upper: bool, track: usize) {
        self.set_track_used(upper, track);
        self.is_modified = true;
        self.written = true;
    }

    fn set_track_used(&mut self, upper: bool, track: usize) {
        self.is_double_sided |= upper;
        self.tracks_used = self.tracks_used.max(track + 1);
    }

    pub(crate) fn build(&mut self, upper: bool, track: usize, body: impl FnOnce(&mut TrackBuilder)) {
        self.set_track_used(upper, track);
        let track = &mut self.tracks[Self::track_index(upper, track)];
        track.length = ibm::BYTES_PER_TRACK;
        body(&mut TrackBuilder {
            pulses: &mut Arc::make_mut(&mut track.pulses)[..],
            index: 0,
            pulses_index: 0,
            last_mfm_bit: false,
            is_mfm: false,
            crc: 0,
        });
    }

    /// The sectors on a track, as a controller would find them.
    pub fn sectors(&self, upper: bool, track: usize) -> Vec<Sector> {
        self.tracks[Self::track_index(upper, track)].find_sectors()
    }

    // SSD/DSD

    pub fn from_ssd(bytes: &[u8], layout: Layout) -> Result<Disc, DiscError> {
        Self::from_dfs(bytes, false, layout)
    }

    /// Tracks interleaved: track 0 side 0, track 0 side 1, track 1 side 0...
    pub fn from_dsd(bytes: &[u8], layout: Layout) -> Result<Disc, DiscError> {
        Self::from_dfs(bytes, true, layout)
    }

    fn from_dfs(bytes: &[u8], double_sided: bool, layout: Layout) -> Result<Disc, DiscError> {
        let sides = if double_sided { 2 } else { 1 };
        if bytes.len().next_multiple_of(SSD_SECTOR_SIZE) > SSD_TRACK_SIZE * SSD_TRACKS * sides {
            return Err(DiscError::TooLarge);
        }

        let mut disc = Disc {
            is_40_track: match layout {
                Layout::Auto => Self::is_forty_track_dfs(bytes, double_sided),
                Layout::Contiguous => false,
                Layout::Expanded40 => true,
            },
            ..Disc::default()
        };
        let step = if disc.is_40_track { 2 } else { 1 };
        // An image can run past its nominal last track as far as the surface allows.
        let num_tracks = (SSD_TRACKS / step).max(Self::tracks_with_data(bytes, sides)).min(ibm::TRACKS_PER_DISC / step);
        for track in 0..num_tracks {
            let first_sector =
                (SSD_SECTORS_PER_TRACK - SSD_TRACK_SKEW * track % SSD_SECTORS_PER_TRACK) % SSD_SECTORS_PER_TRACK;
            for side in 0..sides {
                let track_offset = (track * sides + side) * SSD_TRACK_SIZE;
                disc.build(side == 1, track * step, |b| {
                    // GAP 5, as the index pulse starts.
                    b.append_fm(0xFF, ibm::STD_GAP1_FFS);
                    b.append_fm(0x00, ibm::STD_SYNC_00S);
                    for slot in 0..SSD_SECTORS_PER_TRACK {
                        let sector = (first_sector + slot) % SSD_SECTORS_PER_TRACK;
                        b.reset_crc();
                        b.append_fm_with_clocks(ibm::ID_MARK_DATA_PATTERN, ibm::MARK_CLOCK_PATTERN);
                        b.append_fm_bytes(&[track as u8, 0, sector as u8, 1]);
                        b.append_crc();
                        // GAP 2.
                        b.append_fm(0xFF, ibm::STD_GAP2_FFS);
                        b.append_fm(0x00, ibm::STD_SYNC_00S);
                        b.reset_crc();
                        b.append_fm_with_clocks(ibm::DATA_MARK_DATA_PATTERN, ibm::MARK_CLOCK_PATTERN);
                        // (What the image hasn't got is zeros.)
                        let data = bytes.get(track_offset + sector * SSD_SECTOR_SIZE..).unwrap_or(&[]);
                        let data = &data[..data.len().min(SSD_SECTOR_SIZE)];
                        b.append_fm_bytes(data);
                        b.append_fm(0, SSD_SECTOR_SIZE - data.len());
                        b.append_crc();
                        if slot != SSD_SECTORS_PER_TRACK - 1 {
                            // GAP 3.
                            b.append_fm(0xFF, ibm::STD_10_SECTOR_GAP3_FFS);
                            b.append_fm(0x00, ibm::STD_SYNC_00S);
                        }
                    }
                    b.fill_fm(0xFF);
                });
            }
        }
        Ok(disc)
    }

    /// How many logical tracks hold anything, ignoring trailing zeros.
    fn tracks_with_data(data: &[u8], sides: usize) -> usize {
        data.iter().rposition(|b| *b != 0).map_or(0, |last| last / (SSD_TRACK_SIZE * sides) + 1)
    }

    /// Whether an SSD/DSD image was written by a 40-track drive. Only the catalogue can say: images are routinely padded
    /// or cut short.
    pub fn is_forty_track_dfs(data: &[u8], double_sided: bool) -> bool {
        if data.len() < 2 * SSD_SECTOR_SIZE {
            return false;
        }
        let entry_bytes = data[0x105] as usize;
        if entry_bytes % 8 != 0 || entry_bytes > 31 * 8 {
            return false;
        }
        let sectors = (data[0x106] as usize & 3) << 8 | data[0x107] as usize;
        if sectors == 0 || sectors > SSD_TRACKS / 2 * SSD_SECTORS_PER_TRACK {
            return false;
        }
        Self::tracks_with_data(data, if double_sided { 2 } else { 1 }) <= ibm::TRACKS_PER_DISC / 2
    }

    /// Why a sector won't fit in an SSD/DSD image, or None if it will.
    fn ssd_shortfall(sector: &Sector) -> Option<String> {
        if sector.has_data_crc_error || sector.has_header_crc_error {
            return Some("with a CRC error".into());
        }
        let Some(data) = &sector.data else { return Some("with no data".into()) };
        if sector.sector_number() >= SSD_SECTORS_PER_TRACK {
            Some(format!("numbered past the {SSD_SECTORS_PER_TRACK} a track holds"))
        } else if data.len() != SSD_SECTOR_SIZE {
            Some(format!("not {SSD_SECTOR_SIZE} bytes"))
        } else if sector.track_number() >= SSD_TRACKS {
            Some(format!("past track {SSD_TRACKS}"))
        } else {
            None
        }
    }

    /// What the disc holds that an SSD/DSD can't, worst first.
    pub fn ssd_shortfalls(&self) -> Vec<String> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for track in 0..self.tracks_used {
            for upper in if self.is_double_sided { &[false, true][..] } else { &[false] } {
                for shortfall in self.sectors(*upper, track).iter().filter_map(Self::ssd_shortfall) {
                    *counts.entry(shortfall).or_default() += 1;
                }
            }
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts.iter().map(|(what, n)| format!("{n} sector{} {what}", if *n == 1 { "" } else { "s" })).collect()
    }

    /// The disc as an .ssd (or .dsd if double-sided). Sectors go where their headers say, so a 40-track layout comes back
    /// contiguous. An error if the disc holds anything an SSD/DSD can't, unless `force`.
    pub fn to_ssd_or_dsd(&self, force: bool) -> Result<Vec<u8>, DiscError> {
        if !force {
            let shortfalls = self.ssd_shortfalls();
            if !shortfalls.is_empty() {
                return Err(DiscError::NotDFSImage(shortfalls));
            }
        }
        let sides = if self.is_double_sided { 2 } else { 1 };
        let mut result = vec![0; sides * SSD_TRACKS * SSD_TRACK_SIZE];
        let mut num_tracks = 0;
        for track in 0..self.tracks_used {
            for side in 0..sides {
                for sector in self.sectors(side == 1, track) {
                    let (None, Some(data)) = (Self::ssd_shortfall(&sector), &sector.data) else { continue };
                    let offset = (sector.track_number() * sides + side) * SSD_TRACK_SIZE
                        + sector.sector_number() * SSD_SECTOR_SIZE;
                    result[offset..offset + SSD_SECTOR_SIZE].copy_from_slice(data);
                    num_tracks = num_tracks.max(sector.track_number() + 1);
                }
            }
        }
        result.truncate(num_tracks * sides * SSD_TRACK_SIZE);
        Ok(result)
    }

    pub fn from_image(bytes: &[u8], format: ImageFormat) -> Result<Disc, DiscError> {
        match format {
            ImageFormat::Ssd => Self::from_ssd(bytes, Layout::Auto),
            ImageFormat::Dsd => Self::from_dsd(bytes, Layout::Auto),
            ImageFormat::Adf => Self::from_mfm(bytes, &ADFS_S),
            ImageFormat::Adl => Self::from_mfm(bytes, &ADFS_L),
            ImageFormat::Img => Self::from_mfm(bytes, &DOS_PLUS_800K),
            ImageFormat::Dos => Self::from_mfm(bytes, &DOS_720K),
        }
    }

    /// Reads an image, by its file name's extension (DFS .ssd if unknown).
    pub fn from_image_named(bytes: &[u8], path: &str) -> Result<Disc, DiscError> {
        Self::from_image(bytes, ImageFormat::from_path(path).unwrap_or(ImageFormat::Ssd))
    }

    /// The disc as an image file of `format`.
    pub fn to_image(&self, format: ImageFormat) -> Result<Vec<u8>, DiscError> {
        match format {
            ImageFormat::Ssd | ImageFormat::Dsd => self.to_ssd_or_dsd(false),
            // ADFS (MFM; for a 1770, not readable by the 8271): 40 or 80 tracks, so other tools accept it.
            ImageFormat::Adf => Ok(self.to_mfm(&ADFS_S)),
            ImageFormat::Adl => Ok(self.to_mfm(&ADFS_L)),
            ImageFormat::Img => Ok(self.to_mfm(&DOS_PLUS_800K)),
            ImageFormat::Dos => Ok(self.to_mfm(&DOS_720K)),
        }
    }

    // MFM sector images (ADFS, DOS)

    fn from_mfm(data: &[u8], g: &MFMGeometry) -> Result<Disc, DiscError> {
        if !data.len().is_multiple_of(g.sector_size) {
            return Err(DiscError::BadSize);
        }
        if data.len() > g.track_size() * SSD_TRACKS * g.sides {
            return Err(DiscError::TooLarge);
        }
        let mut disc = Disc::default();
        let blank = vec![0; g.sector_size];
        let mut sectors = data.chunks(g.sector_size);
        for track in 0..data.len().div_ceil(g.track_size() * g.sides) {
            for side in 0..g.sides {
                // The 177x datasheet's recommended gaps.
                disc.build(side == 1, track, |b| {
                    b.append_mfm(0x4E, 60);
                    for sector in 0..g.sectors_per_track {
                        b.append_mfm(0x00, 12);
                        b.reset_crc();
                        b.append_mfm_3x_a1_sync();
                        b.append_mfm(ibm::ID_MARK_DATA_PATTERN, 1);
                        let side_in_id = if g.side_in_id { side as u8 } else { 0 };
                        b.append_mfm_bytes(&[track as u8, side_in_id, (g.first_sector + sector) as u8, g.size_code()]);
                        b.append_crc();
                        b.append_mfm(0x4E, 22);
                        b.append_mfm(0x00, 12);
                        b.reset_crc();
                        b.append_mfm_3x_a1_sync();
                        b.append_mfm(ibm::DATA_MARK_DATA_PATTERN, 1);
                        b.append_mfm_bytes(sectors.next().unwrap_or(&blank));
                        b.append_crc();
                        b.append_mfm(0x4E, g.gap3);
                    }
                    b.fill_mfm(0x4E);
                });
            }
        }
        Ok(disc)
    }

    /// The disc's MFM sectors of `g`'s size as an image (80 tracks, or 40 if that's all there is and `g` allows it).
    fn to_mfm(&self, g: &MFMGeometry) -> Vec<u8> {
        let mut result = vec![0; SSD_TRACKS * g.sides * g.track_size()];
        let mut num_tracks = 0;
        for track in 0..self.tracks_used.min(SSD_TRACKS) {
            for side in 0..g.sides {
                for sector in self.sectors(side == 1, track) {
                    let Some(data) = &sector.data else { continue };
                    let Some(index) = sector.sector_number().checked_sub(g.first_sector) else { continue };
                    if !sector.is_mfm
                        || sector.has_data_crc_error
                        || data.len() != g.sector_size
                        || index >= g.sectors_per_track
                        || sector.track_number() >= SSD_TRACKS
                    {
                        continue;
                    }
                    let offset = (sector.track_number() * g.sides + side) * g.track_size() + index * g.sector_size;
                    result[offset..offset + g.sector_size].copy_from_slice(data);
                    num_tracks = num_tracks.max(sector.track_number() + 1);
                }
            }
        }
        let tracks = if g.allows_40_tracks && num_tracks <= 40 { 40 } else { SSD_TRACKS };
        result.truncate(tracks * g.sides * g.track_size());
        result
    }
}

/// How an image of MFM sectors lays them out: `sectors_per_track` sectors of `sector_size` bytes, numbered from
/// `first_sector`, track by track (both sides of each in turn, if `sides` is 2).
struct MFMGeometry {
    sector_size: usize,
    sectors_per_track: usize,
    first_sector: usize,
    sides: usize,
    /// The gap after each sector's data.
    gap3: usize,
    /// The side in each sector ID (ADFS leaves it 0).
    side_in_id: bool,
    /// Whether an image of 40 tracks' data is written as 40 tracks.
    allows_40_tracks: bool,
}

impl MFMGeometry {
    fn track_size(&self) -> usize {
        self.sector_size * self.sectors_per_track
    }
    fn size_code(&self) -> u8 {
        (self.sector_size / 128).trailing_zeros() as u8
    }
}

const ADFS_S: MFMGeometry = MFMGeometry {
    sector_size: 256,
    sectors_per_track: 16,
    first_sector: 0,
    sides: 1,
    gap3: 24,
    side_in_id: false,
    allows_40_tracks: true,
};
const ADFS_L: MFMGeometry = MFMGeometry { sides: 2, ..ADFS_S };
const DOS_PLUS_800K: MFMGeometry = MFMGeometry {
    sector_size: 1024,
    sectors_per_track: 5,
    first_sector: 1,
    sides: 2,
    gap3: 40,
    side_in_id: true,
    allows_40_tracks: false,
};
const DOS_720K: MFMGeometry = MFMGeometry { sector_size: 512, sectors_per_track: 9, gap3: 84, ..DOS_PLUS_800K };
