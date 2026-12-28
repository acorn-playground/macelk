use std::fmt;
use std::io::Cursor;

use serde::{Deserialize, Serialize};

use super::electron_state::{RestoreError, Snapshot};
use crate::devices::DateParts;
use crate::machine::{Configuration, Electron};

const MAGIC: &str = "macelk save state";

/// A save state file (.elkstate): everything needed to bring a machine back exactly, including its ROMs and discs (with any
/// unsaved writes). Binary plist, compressed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SaveStateFile {
    format: String,
    pub created: plist::Date,
    pub configuration: Configuration,
    pub snapshot: Snapshot,
}

#[derive(Debug)]
pub enum FileError {
    NotASaveState,
    /// It's a property list, but not the right one.
    Unreadable(plist::Error),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotASaveState => f.write_str("this isn't a MacElk save state"),
            Self::Unreadable(error) => write!(f, "the save state can't be read: {error}"),
        }
    }
}

impl SaveStateFile {
    pub const FILE_EXTENSION: &str = "elkstate";

    /// Captures `machine`'s state. (The time is the host's to give.)
    pub fn new(machine: &Electron, created: plist::Date) -> Self {
        SaveStateFile {
            format: MAGIC.to_owned(),
            created,
            configuration: machine.configuration().clone(),
            snapshot: machine.snapshot(),
        }
    }

    /// Builds a machine in this state.
    pub fn make_machine(&self, now: &DateParts) -> Result<Electron, RestoreError> {
        let mut machine = Electron::new(self.configuration.clone(), now);
        // The snapshot includes the discs, exactly.
        machine.restore(&self.snapshot)?;
        Ok(machine)
    }

    /// The file: compressed with LZFSE (as the Compression framework's), or on WebAssembly, the plain binary plist that
    /// `portable_data` gives.
    pub fn data(&self) -> Result<Vec<u8>, plist::Error> {
        let plist = self.portable_data()?;
        #[cfg(target_family = "wasm")]
        return Ok(plist);
        #[cfg(not(target_family = "wasm"))]
        {
            let mut compressed = Vec::new();
            match lzfse_rust::encode_bytes(&plist, &mut compressed) {
                Ok(_) => Ok(compressed),
                // (Which every build reads too.)
                Err(_) => Ok(plist),
            }
        }
    }

    /// The file uncompressed: a binary plist, which every build of MacElk reads.
    pub fn portable_data(&self) -> Result<Vec<u8>, plist::Error> {
        let mut data = Vec::new();
        plist::to_writer_binary(&mut data, self)?;
        Ok(data)
    }

    /// Reads a file that `data` or `portable_data` wrote.
    pub fn read(data: &[u8]) -> Result<Self, FileError> {
        let file = if data.starts_with(b"bplist") {
            Self::from_plist(data)?
        } else {
            // (The web build is given only uncompressed files.)
            #[cfg(target_family = "wasm")]
            return Err(FileError::NotASaveState);
            #[cfg(not(target_family = "wasm"))]
            {
                let mut plist = Vec::new();
                lzfse_rust::decode_bytes(data, &mut plist).map_err(|_| FileError::NotASaveState)?;
                Self::from_plist(&plist)?
            }
        };
        if file.format == MAGIC { Ok(file) } else { Err(FileError::NotASaveState) }
    }

    fn from_plist(plist: &[u8]) -> Result<Self, FileError> {
        plist::from_reader(Cursor::new(plist)).map_err(FileError::Unreadable)
    }
}
