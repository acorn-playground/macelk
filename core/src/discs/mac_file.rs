use super::adfs_disc::ADFSDisc;
use super::bbc_basic::{self, BasicError};
use super::dfs_disc::DFSDisc;
use super::dfs_editing::DiscEditError;
use super::disc_volume::{Attributes, DiscVolume, Location};
use super::inf_file::InfFile;
use crate::portability::paths;

/// A Mac file or folder on its way onto a disc, with its BBC name and addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacFile {
    pub name: String,
    pub attributes: Attributes,
    /// None for a folder.
    pub contents: Option<Vec<u8>>,
    pub children: Vec<MacFile>,
}

impl MacFile {
    /// A file called `mac_name`, with its .inf's text if it has one. Without one, a .bas file of text is tokenised as BASIC
    /// would, and a .txt file's lines end in CRs, for *TYPE and *EXEC. (The host reads the files, and leaves out .inf files
    /// themselves, and folders on DFS.)
    pub fn new(mac_name: &str, mut bytes: Vec<u8>, inf: Option<&str>, adfs: bool) -> Result<Self, BasicError> {
        if let Some(inf) = inf.and_then(InfFile::parse) {
            let leaf = inf.name.split('.').rfind(|part| !part.is_empty()).unwrap_or(&inf.name);
            return Ok(MacFile {
                name: if adfs { leaf.to_string() } else { inf.name },
                attributes: Attributes {
                    load_address: inf.load_address,
                    execution_address: inf.execution_address,
                    locked: inf.locked,
                },
                contents: Some(bytes),
                children: Vec::new(),
            });
        }
        let mut attributes = Attributes::default();
        let extension = paths::file_extension(mac_name).to_lowercase();
        if extension == "bas" && !bbc_basic::is_program(&bytes) {
            bytes = bbc_basic::tokenise(&String::from_utf8_lossy(&bytes))?;
            // As SAVE leaves them on a Model B: PAGE, and BASIC's entry.
            attributes.load_address = 0xFFFF_1900;
            attributes.execution_address = 0xFFFF_8023;
        } else if extension == "txt" {
            bytes = with_cr_line_ends(&bytes);
        }
        Ok(MacFile { name: Self::bbc_name(mac_name, adfs), attributes, contents: Some(bytes), children: Vec::new() })
    }

    /// A folder, for ADFS.
    pub fn folder(mac_name: &str, children: Vec<MacFile>) -> Self {
        let name = Self::bbc_name(mac_name, true);
        MacFile { name, attributes: Attributes::default(), contents: None, children }
    }

    /// A Mac file name as a BBC one: "/" back from ":", a DFS directory kept ("W.DATA"), any other extension dropped, cut to
    /// fit.
    pub fn bbc_name(mac_name: &str, adfs: bool) -> String {
        let name = InfFile::bbc_name(mac_name);
        let max_length = if adfs { ADFSDisc::MAX_NAME_LENGTH } else { DFSDisc::MAX_NAME_LENGTH };
        let cut = |name: &str| name.chars().take(max_length).collect::<String>();
        if !adfs
            && let Some((directory, leaf)) = name.split_once('.')
            && directory.chars().count() == 1
            && !leaf.contains('.')
        {
            return format!("{directory}.{}", cut(leaf));
        }
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
        cut(&stem.replace([' ', '.'], "_"))
    }

    pub fn add_to(&self, volume: &mut DiscVolume, location: Location) -> Result<(), DiscEditError> {
        if let Some(contents) = &self.contents {
            return volume.save(location, &self.name, &self.attributes, contents);
        }
        // A folder: an ADFS directory (or the one there already).
        let id = self.name.to_uppercase();
        if !volume.items(location)?.iter().any(|item| item.id() == id) {
            volume.create_directory(location, &self.name)?;
        }
        let directory = volume
            .items(location)?
            .into_iter()
            .find(|item| item.id() == id && item.is_directory)
            .ok_or_else(|| DiscEditError::FileExists(self.name.clone()))?;
        let inner = Location { directory: directory.start_sector, ..location };
        self.children.iter().try_for_each(|child| child.add_to(volume, inner))
    }
}

/// CR LF and LF line ends as CRs.
fn with_cr_line_ends(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for (i, &byte) in bytes.iter().enumerate() {
        match byte {
            b'\n' if i > 0 && bytes[i - 1] == b'\r' => {}
            b'\n' => out.push(b'\r'),
            _ => out.push(byte),
        }
    }
    out
}
