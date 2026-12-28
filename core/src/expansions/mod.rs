//! What plugs into the Electron's expansion port, and the cartridges that plug into a Plus 1.

pub mod banked_cartridges;
pub mod click_cartridge;
pub mod disc_cartridges;
pub mod elk_sd_cartridge;
pub mod expansion;
pub mod plus1;
pub mod plus3;
pub mod ram_cartridges;
pub mod rom_box;
pub mod tube_cartridge;

pub use banked_cartridges::{MegaGamesCartridge, StopPress64Cartridge};
pub use click_cartridge::ClickCartridge;
pub use disc_cartridges::DiscCartridge;
pub use elk_sd_cartridge::ElkSDCartridge;
pub use expansion::{Cartridge, CartridgeAccess, Expansions, ROMCartridge, Select, SoundExpansion};
pub use plus1::Plus1;
pub use plus3::Plus3;
pub use ram_cartridges::{BatteryBackedRAMCartridge, QuarterMegRAMCartridge};
pub use rom_box::{FirstByteJoystick, FirstBytePrinter, ROMBox};
pub use tube_cartridge::TubeCartridge;

#[cfg(test)]
mod tests;
