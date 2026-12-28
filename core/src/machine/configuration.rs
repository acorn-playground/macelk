//! What an Electron is made of: its ROMs, its memory, and what's plugged into it.

use serde::{Deserialize, Serialize};

use crate::expansions::disc_cartridges;
use crate::expansions::rom_box::Socket;
use crate::state::ByteArray;
use crate::state::swift::{gaps, present};

/// The ROM images the machine and its expansions use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ROMSet {
    pub os: ByteArray,
    pub basic: ByteArray,
    pub plus1: Option<ByteArray>,
    pub adfs: Option<ByteArray>,
    pub dfs: Option<ByteArray>,
    #[serde(rename = "mrbOS")]
    pub mrb_os: Option<ByteArray>,
    pub sound_expansion: Option<ByteArray>,
    /// The 6502 Second Processor's Tube OS (Tube 1.10).
    pub tube_client: Option<ByteArray>,
}

/// Faster RAM fitted inside the case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MemoryUpgrade {
    #[default]
    None,
    /// A Slogger or Elektuur Turbo board: the bottom 8K (the OS's workspace, the stack, page zero) in fast RAM of its own.
    Turbo,
    /// Slogger's Master RAM Board in Turbo mode: the bottom 12K fast.
    MasterRAMBoardTurbo,
    /// The Master RAM Board in 64K (shadow) mode: everything but the screen in 32K of its own, so BASIC has 28K in every
    /// mode. Its OS 3.00 replaces OS 1.00.
    MasterRAMBoardShadow,
}

impl MemoryUpgrade {
    pub const ALL: [Self; 4] = [Self::None, Self::Turbo, Self::MasterRAMBoardTurbo, Self::MasterRAMBoardShadow];

    pub fn uses_master_ram_board(self) -> bool {
        matches!(self, Self::MasterRAMBoardTurbo | Self::MasterRAMBoardShadow)
    }
}

/// What's in a cartridge slot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CartridgeKind {
    /// A ROM cartridge: one image (8K, 16K or 32K), or the two halves.
    #[serde(rename = "rom")]
    ROM {
        name: String,
        #[serde(default, deserialize_with = "present")]
        lower: Option<ByteArray>,
        #[serde(default, deserialize_with = "present")]
        upper: Option<ByteArray>,
    },
    /// Complex Software Systems' Sound Expansion.
    SoundExpansion {},
    /// ACP's Advanced Battery-backed RAM (32K), with what it held.
    BatteryBackedRAM {
        #[serde(default, deserialize_with = "present")]
        contents: Option<ByteArray>,
    },
    /// ACP's Advanced Quarter Meg RAM (256K).
    QuarterMegRAM {},
    /// Acorn's Tube interface with a 6502 Second Processor, and the Electron Tube host ROM (elk-tube-1.21.rom) if there is
    /// one.
    Tube {
        #[serde(rename = "hostROM", default, deserialize_with = "present")]
        host_rom: Option<ByteArray>,
    },
    /// A disc interface cartridge, with its DFS ROM (8K, 16K or 32K).
    Disc {
        #[serde(rename = "_0")]
        model: disc_cartridges::Model,
        rom: ByteArray,
    },
    /// The Mega Games Cartridge, with its flash image (up to 4MB).
    MegaGames { image: ByteArray },
    /// Slogger's Stop Press 64, with its ROMs.
    StopPress64 { rom: ByteArray },
    /// Slogger's Click, with its ROM and what its RAM held.
    Click {
        rom: ByteArray,
        #[serde(default, deserialize_with = "present")]
        ram: Option<ByteArray>,
    },
    /// RAMTOP Retro's ElkSD-Plus 1, with its MMFS ROM (the card is `Electron::set_sd_card_storage`'s).
    #[serde(rename = "elkSD")]
    ElkSD { rom: ByteArray },
}

/// A joystick interface on the expansion port (other than the Plus 1's analogue port).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JoystickInterface {
    /// First Byte's: one digital joystick at &FCC0.
    FirstByte,
}

/// A printer interface on the expansion port (other than the Plus 1's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrinterInterface {
    /// First Byte's: a Centronics port at &FC71.
    FirstByte,
}

/// The disc filing systems a Plus 3 has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiscFilingSystem {
    /// Acorn's ADFS 1.00, as the Plus 3 came.
    #[serde(rename = "adfs")]
    ADFS,
    /// ADFS, with ACP's 1770 DFS 2.20 too (in page 3) for DFS discs.
    #[serde(rename = "adfsAndDFS")]
    ADFSAndDFS,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Configuration {
    pub memory: MemoryUpgrade,
    pub plus1: bool,
    /// The Plus 1's slots: front (SK1), then rear (SK2).
    #[serde(with = "gaps")]
    pub cartridges: Vec<Option<CartridgeKind>>,
    /// A Plus 3, with these filing systems; None if none.
    pub plus3: Option<DiscFilingSystem>,
    /// A digital joystick interface; None if none.
    pub joystick_interface: Option<JoystickInterface>,
    /// A printer interface; None if none.
    pub printer_interface: Option<PrinterInterface>,
    /// Sideways ROM and RAM sockets (a ROMBox); none if empty.
    pub rom_box: Vec<Socket>,
    pub roms: ROMSet,
}

impl Configuration {
    /// A plain Electron with these ROMs.
    pub fn new(roms: ROMSet) -> Self {
        Configuration {
            memory: MemoryUpgrade::None,
            plus1: false,
            cartridges: vec![None, None],
            plus3: None,
            joystick_interface: None,
            printer_interface: None,
            rom_box: Vec::new(),
            roms,
        }
    }
}
