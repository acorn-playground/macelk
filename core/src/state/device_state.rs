use serde::{Deserialize, Serialize};

use super::swift::Payload;
use crate::expansions::banked_cartridges::{MegaGamesState, StopPress64State};
use crate::expansions::click_cartridge::ClickState;
use crate::expansions::disc_cartridges::DiscCartridgeState;
use crate::expansions::elk_sd_cartridge::ElkSDState;
use crate::expansions::expansion::SoundExpansionState;
use crate::expansions::plus1::Plus1State;
use crate::expansions::plus3::Plus3State;
use crate::expansions::ram_cartridges::{BatteryBackedRAMState, QuarterMegRAMState};
use crate::expansions::rom_box::{FirstByteJoystickState, ROMBoxState};
use crate::expansions::tube_cartridge::TubeState;

/// An expansion's or cartridge's state, in a snapshot: one case per kind of device that has any.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum DeviceState {
    None {},
    Plus1(Payload<Plus1State>),
    Plus3(Payload<Plus3State>),
    SoundExpansion(Payload<SoundExpansionState>),
    BatteryBackedRAM(Payload<BatteryBackedRAMState>),
    QuarterMegRAM(Payload<QuarterMegRAMState>),
    #[serde(rename = "romBox")]
    ROMBox(Payload<ROMBoxState>),
    FirstByteJoystick(Payload<FirstByteJoystickState>),
    Tube(Payload<TubeState>),
    DiscCartridge(Payload<DiscCartridgeState>),
    MegaGames(Payload<MegaGamesState>),
    StopPress64(Payload<StopPress64State>),
    Click(Payload<ClickState>),
    #[serde(rename = "elkSD")]
    ElkSD(Payload<ElkSDState>),
}
