// A SCSI hard disc, as BeebEm and b2 keep one: a .dat file of 256-byte sectors in LBA order, and a 22-byte .dsc file of the
// drive's parameters (what Mode Sense returns). The image may be shorter than the drive: sectors past its end read as
// zeros.
//
// See http://www.cowsarenotpurple.co.uk/bbccomputer/native/adfs.html

/// What the BBC's done to a hard disc, for the host to keep its file up to date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HardDiscChange {
    /// A sector's been written: its number. (`HardDisc::sector` has its bytes.)
    Sector(usize),
    /// Mode Select's set the parameters.
    Parameters,
    /// Format Unit's emptied the drive.
    Formatted,
}

/// A hard disc on the Acorn SCSI interface. Its sectors are kept in memory; `take_changes` tells of each write, to keep the
/// file up to date.
#[derive(Clone)]
pub struct HardDisc {
    image: Vec<u8>,
    parameters: [u8; HardDisc::PARAMETERS_SIZE],
    changes: Vec<HardDiscChange>,
}

impl HardDisc {
    /// BBC hard discs have 33 sectors a track.
    pub const SECTORS_PER_TRACK: usize = 33;
    pub const PARAMETERS_SIZE: usize = 22;

    /// `parameters`: the .dsc file's 22 bytes, or None for b2's default (the largest drive 8-bit ADFS can use).
    pub fn new(image: Vec<u8>, parameters: Option<&[u8]>) -> Self {
        let parameters = parameters.and_then(|bytes| bytes.try_into().ok()).unwrap_or_else(|| {
            let mut dsc = [0; Self::PARAMETERS_SIZE];
            dsc[3] = 0x80;
            dsc[10] = 1;
            dsc[12] = 1;
            dsc[13..15].copy_from_slice(&6356u16.to_be_bytes());
            dsc[15] = 10;
            dsc[17] = 0x80;
            dsc[19] = 0x80;
            dsc
        });
        HardDisc { image, parameters, changes: Vec::new() }
    }

    pub fn image(&self) -> &[u8] {
        &self.image
    }
    pub fn parameters(&self) -> &[u8; Self::PARAMETERS_SIZE] {
        &self.parameters
    }
    pub fn heads(&self) -> usize {
        self.parameters[15] as usize
    }
    pub fn cylinders(&self) -> usize {
        (self.parameters[13] as usize) << 8 | self.parameters[14] as usize
    }
    pub fn sector_count(&self) -> usize {
        self.heads() * self.cylinders() * Self::SECTORS_PER_TRACK
    }

    /// What's changed since the last call, oldest first.
    pub fn take_changes(&mut self) -> Vec<HardDiscChange> {
        std::mem::take(&mut self.changes)
    }

    pub fn has_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn is_valid(&self, lba: usize) -> bool {
        lba < self.sector_count()
    }

    /// A sector's 256 bytes: zeros past the image's end.
    pub fn sector(&self, lba: usize) -> [u8; 256] {
        let mut sector = [0; 256];
        let held = self.image.get(lba * 256..).unwrap_or_default();
        let count = held.len().min(256);
        sector[..count].copy_from_slice(&held[..count]);
        sector
    }

    pub fn write_sector(&mut self, lba: usize, bytes: &[u8; 256]) {
        let start = lba * 256;
        if self.image.len() < start + 256 {
            self.image.resize(start + 256, 0);
        }
        self.image[start..start + 256].copy_from_slice(bytes);
        self.changes.push(HardDiscChange::Sector(lba));
    }

    pub fn set_parameters(&mut self, bytes: &[u8]) -> bool {
        let Some(parameters) = bytes.first_chunk() else { return false };
        self.parameters = *parameters;
        self.changes.push(HardDiscChange::Parameters);
        true
    }

    /// Format Unit: the drive's emptied (as b2 truncates its file).
    pub fn format(&mut self) {
        self.image.clear();
        self.changes.push(HardDiscChange::Formatted);
    }
}
