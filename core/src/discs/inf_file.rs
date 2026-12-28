use serde::{Deserialize, Serialize};

/// A .inf file: the BBC name, addresses and lock of the file it sits beside, as BBC tools leave them when files come off a
/// disc (`$.NAME FFFF1900 FFFF8023 00000123 L`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfFile {
    /// The BBC name, with its DFS directory if it has one ("$.NAME").
    pub name: String,
    pub load_address: u32,
    pub execution_address: u32,
    pub length: Option<usize>,
    pub locked: bool,
}

impl InfFile {
    /// Reads the forms tools write: the name, then load, execution and length in hex (six-digit addresses from FF meaning
    /// the I/O processor, as eight from FFFF do), then L or Locked, or other fields (CRC=...), which are ignored.
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split_whitespace();
        let name = fields.next()?.to_string();
        let mut numbers: Vec<(u32, usize)> = Vec::new();
        let mut locked = false;
        for field in fields {
            if matches!(field.to_uppercase().as_str(), "L" | "LOCKED") {
                locked = true;
            } else if numbers.len() < 3
                && field.len() <= 8
                && let Ok(number) = u32::from_str_radix(field, 16)
            {
                numbers.push((number, field.len()));
            }
        }
        let address = |n: usize| match numbers.get(n) {
            Some(&(value, digits)) if digits <= 6 && value >> 16 == 0xFF => 0xFFFF_0000 | value & 0xFFFF,
            Some(&(value, _)) => value,
            None => 0,
        };
        Some(InfFile {
            name,
            load_address: address(0),
            execution_address: address(1),
            length: numbers.get(2).map(|&(value, _)| value as usize),
            locked,
        })
    }

    pub fn text(&self) -> String {
        let mut line = format!("{:<9} {:08X} {:08X}", self.name, self.load_address, self.execution_address);
        if let Some(length) = self.length {
            line += &format!(" {length:08X}");
        }
        if self.locked {
            line += " L";
        }
        line + "\n"
    }

    /// A BBC name as a Mac file name: "/" (which DFS and ADFS allow) as ":", which Finder shows as "/".
    pub fn mac_name(bbc_name: &str) -> String {
        bbc_name.replace('/', ":")
    }

    pub fn bbc_name(mac_name: &str) -> String {
        mac_name.replace(':', "/")
    }
}
