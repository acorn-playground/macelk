//! A machine's configuration as it crosses the C API: a property list with the images as data. (Save states keep them as
//! arrays of numbers, as Swift encodes `[UInt8]`, which take far longer to read and write.)

use elk_core::expansions::disc_cartridges::Model;
use elk_core::expansions::rom_box;
use elk_core::machine::Configuration;
use elk_core::machine::configuration::{
    CartridgeKind, DiscFilingSystem, JoystickInterface, MemoryUpgrade, PrinterInterface, ROMSet,
};
use elk_core::state::{ByteArray, Data};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireConfiguration {
    memory: MemoryUpgrade,
    plus1: bool,
    cartridges: Vec<WireCartridge>,
    plus3: Option<DiscFilingSystem>,
    joystick_interface: Option<JoystickInterface>,
    printer_interface: Option<PrinterInterface>,
    rom_box: Vec<Socket>,
    roms: ROMs,
}

/// A cartridge: which kind ("none" for an empty slot), and what's in it, by what the kind makes of them.
#[derive(Default, Serialize, Deserialize)]
struct WireCartridge {
    kind: String,
    name: Option<String>,
    model: Option<Model>,
    first: Option<Data>,
    second: Option<Data>,
}

#[derive(Serialize, Deserialize)]
struct Socket {
    page: u8,
    name: String,
    image: Data,
    writable: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ROMs {
    os: Data,
    basic: Data,
    plus1: Option<Data>,
    adfs: Option<Data>,
    dfs: Option<Data>,
    #[serde(rename = "mrbOS")]
    mrb_os: Option<Data>,
    sound_expansion: Option<Data>,
    tube_client: Option<Data>,
}

fn data(bytes: &ByteArray) -> Data {
    Data(bytes.to_vec())
}

fn some_data(bytes: &Option<ByteArray>) -> Option<Data> {
    bytes.as_ref().map(data)
}

fn some_bytes(data: Option<Data>) -> Option<ByteArray> {
    data.map(|data| data.0.into())
}

impl From<&Configuration> for WireConfiguration {
    fn from(c: &Configuration) -> Self {
        let sockets = c.rom_box.iter();
        WireConfiguration {
            memory: c.memory,
            plus1: c.plus1,
            cartridges: c.cartridges.iter().map(|kind| kind.as_ref().map_or_else(empty, WireCartridge::from)).collect(),
            plus3: c.plus3,
            joystick_interface: c.joystick_interface,
            printer_interface: c.printer_interface,
            rom_box: sockets
                .map(|s| Socket { page: s.page, name: s.name.clone(), image: data(&s.image), writable: s.writable })
                .collect(),
            roms: ROMs {
                os: data(&c.roms.os),
                basic: data(&c.roms.basic),
                plus1: some_data(&c.roms.plus1),
                adfs: some_data(&c.roms.adfs),
                dfs: some_data(&c.roms.dfs),
                mrb_os: some_data(&c.roms.mrb_os),
                sound_expansion: some_data(&c.roms.sound_expansion),
                tube_client: some_data(&c.roms.tube_client),
            },
        }
    }
}

impl WireConfiguration {
    /// None if there's a cartridge that isn't one.
    pub fn configuration(self) -> Option<Configuration> {
        let mut c = Configuration::new(ROMSet {
            os: self.roms.os.0.into(),
            basic: self.roms.basic.0.into(),
            plus1: some_bytes(self.roms.plus1),
            adfs: some_bytes(self.roms.adfs),
            dfs: some_bytes(self.roms.dfs),
            mrb_os: some_bytes(self.roms.mrb_os),
            sound_expansion: some_bytes(self.roms.sound_expansion),
            tube_client: some_bytes(self.roms.tube_client),
        });
        c.memory = self.memory;
        c.plus1 = self.plus1;
        c.cartridges = self.cartridges.into_iter().map(WireCartridge::kind).collect::<Option<_>>()?;
        c.plus3 = self.plus3;
        c.joystick_interface = self.joystick_interface;
        c.printer_interface = self.printer_interface;
        let sockets = self.rom_box.into_iter();
        c.rom_box = sockets
            .map(|s| rom_box::Socket { page: s.page, name: s.name, image: s.image.0.into(), writable: s.writable })
            .collect();
        Some(c)
    }
}

fn empty() -> WireCartridge {
    WireCartridge { kind: "none".to_owned(), ..Default::default() }
}

impl From<&CartridgeKind> for WireCartridge {
    fn from(kind: &CartridgeKind) -> Self {
        let (name, first) = match kind {
            CartridgeKind::ROM { name, lower, upper } => {
                return WireCartridge {
                    kind: "rom".to_owned(),
                    name: Some(name.clone()),
                    model: None,
                    first: some_data(lower),
                    second: some_data(upper),
                };
            }
            CartridgeKind::SoundExpansion {} => ("soundExpansion", None),
            CartridgeKind::BatteryBackedRAM { contents } => ("batteryBackedRAM", some_data(contents)),
            CartridgeKind::QuarterMegRAM {} => ("quarterMegRAM", None),
            CartridgeKind::Tube { host_rom } => ("tube", some_data(host_rom)),
            CartridgeKind::Disc { model, rom } => {
                return WireCartridge {
                    kind: "disc".to_owned(),
                    model: Some(*model),
                    first: Some(data(rom)),
                    ..Default::default()
                };
            }
            CartridgeKind::MegaGames { image } => ("megaGames", Some(data(image))),
            CartridgeKind::StopPress64 { rom } => ("stopPress64", Some(data(rom))),
            CartridgeKind::Click { rom, ram } => {
                return WireCartridge {
                    kind: "click".to_owned(),
                    first: Some(data(rom)),
                    second: some_data(ram),
                    ..Default::default()
                };
            }
            CartridgeKind::ElkSD { rom } => ("elkSD", Some(data(rom))),
        };
        WireCartridge { kind: name.to_owned(), first, ..Default::default() }
    }
}

impl WireCartridge {
    /// What's in the slot, if anything; None if that can't be told.
    fn kind(self) -> Option<Option<CartridgeKind>> {
        let (first, second) = (some_bytes(self.first), some_bytes(self.second));
        Some(Some(match self.kind.as_str() {
            "none" => return Some(None),
            "rom" => CartridgeKind::ROM { name: self.name?, lower: first, upper: second },
            "soundExpansion" => CartridgeKind::SoundExpansion {},
            "batteryBackedRAM" => CartridgeKind::BatteryBackedRAM { contents: first },
            "quarterMegRAM" => CartridgeKind::QuarterMegRAM {},
            "tube" => CartridgeKind::Tube { host_rom: first },
            "disc" => CartridgeKind::Disc { model: self.model?, rom: first? },
            "megaGames" => CartridgeKind::MegaGames { image: first? },
            "stopPress64" => CartridgeKind::StopPress64 { rom: first? },
            "click" => CartridgeKind::Click { rom: first?, ram: second },
            "elkSD" => CartridgeKind::ElkSD { rom: first? },
            _ => return None,
        }))
    }
}
