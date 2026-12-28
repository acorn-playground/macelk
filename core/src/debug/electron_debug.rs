//! The machine's side of the debugger: registers by name, the stack, and the hardware's state as labelled rows.

use serde::Serialize;

use super::debug_expression::Context;
use super::debugger::OS_ENTRY_POINTS;
use crate::expansions::{Plus1, Plus3};
use crate::machine::Electron;
use crate::machine::configuration::MemoryUpgrade;
use crate::machine::ula::CommsMode;

/// What expressions see: the registers and flags, CYCLES, memory (as the CPU would read it, without side effects) and the
/// OS's entry points.
impl Context for Electron {
    fn register(&self, name: &str) -> Option<i64> {
        Electron::register(self, name)
    }

    fn read_byte(&self, address: u16) -> u8 {
        self.peek(address)
    }

    fn symbol(&self, name: &str) -> Option<i64> {
        OS_ENTRY_POINTS.iter().find(|(entry, _)| entry.eq_ignore_ascii_case(name)).map(|(_, address)| *address as i64)
    }
}

impl Electron {
    /// Whether the debugger has stopped the machine (`run` does nothing until it's resumed).
    pub fn is_stopped_by_debugger(&self) -> bool {
        self.debugger.as_ref().is_some_and(|debugger| debugger.stop_reason().is_some())
    }

    /// Whether the debugger's looking at every bus access: only while there's something to look for.
    pub fn is_debugger_watching(&self) -> bool {
        self.debug_hooks
    }

    /// The address of the instruction the CPU is about to execute or is in the middle of.
    pub fn instruction_address(&self) -> u16 {
        if self.cpu.is_about_to_execute() { self.cpu.abus } else { self.cpu.opcode_pc() }
    }

    /// Whether the CPU is between instructions (it is at every stop but a watchpoint's).
    pub fn is_at_instruction(&self) -> bool {
        self.cpu.is_about_to_execute()
    }

    /// A register or flag by name (A X Y S P PC, C Z I D V N), or CYCLES.
    pub fn register(&self, name: &str) -> Option<i64> {
        let cpu = &self.cpu;
        Some(match name.to_ascii_uppercase().as_str() {
            "A" => cpu.a as i64,
            "X" => cpu.x as i64,
            "Y" => cpu.y as i64,
            "S" | "SP" => cpu.s as i64,
            "P" => cpu.p() as i64,
            "PC" => self.instruction_address() as i64,
            "C" => cpu.c as i64,
            "Z" => cpu.z as i64,
            "I" => cpu.i as i64,
            "D" => cpu.d as i64,
            "V" => cpu.v as i64,
            "N" => cpu.n as i64,
            "CYCLES" => self.cycles as i64,
            _ => return None,
        })
    }

    /// Sets a register or flag by name. PC can only be set between instructions.
    pub fn set_register(&mut self, name: &str, value: i64) -> Result<(), String> {
        let cpu = &mut self.cpu;
        let byte = value as u8;
        let flag = value != 0;
        match name.to_ascii_uppercase().as_str() {
            "A" => cpu.a = byte,
            "X" => cpu.x = byte,
            "Y" => cpu.y = byte,
            "S" | "SP" => cpu.s = byte,
            "P" => cpu.set_p(byte),
            "PC" => {
                if !cpu.is_about_to_execute() {
                    return Err("PC can only be changed between instructions: step first".into());
                }
                cpu.jump_to(value as u16);
            }
            "C" => cpu.c = flag,
            "Z" => cpu.z = flag,
            "I" => cpu.i = flag,
            "D" => cpu.d = flag,
            "V" => cpu.v = flag,
            "N" => cpu.n = flag,
            _ => return Err(format!("no register {name}")),
        }
        self.keyframe();
        Ok(())
    }

    /// What's on the stack, top first: from S+1 up to &1FF (at most 48 bytes).
    pub fn stack_contents(&self) -> Vec<(u16, u8)> {
        (0x100 + self.cpu.s as u16 + 1..0x200).take(48).map(|address| (address, self.peek(address))).collect()
    }
}

// MARK: Hardware state

/// A device's state as labelled rows, for the debugger.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HardwareSection {
    pub name: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub label: String,
    pub value: String,
}

impl HardwareSection {
    fn new<L: Into<String>>(name: &str, rows: impl IntoIterator<Item = (L, String)>) -> Self {
        let rows = rows.into_iter().map(|(label, value)| Row { label: label.into(), value });
        HardwareSection { name: name.to_owned(), rows: rows.collect() }
    }
}

fn choose(condition: bool, yes: &str, no: &str) -> String {
    (if condition { yes } else { no }).to_owned()
}

impl Electron {
    /// Every device's state.
    pub fn hardware_state(&self) -> Vec<HardwareSection> {
        let mut sections = vec![self.ula_state(), self.ula_sound_and_tape_state(), self.memory_state()];
        sections.extend(self.expansions.plus1.as_deref().map(plus1_state));
        sections.extend(self.expansions.plus3.as_deref().map(plus3_state));
        if let Some(rom_box) = &self.expansions.rom_box {
            let rows = rom_box
                .sockets
                .iter()
                .map(|socket| (format!("Page {}", socket.page), choose(socket.writable, "RAM", &socket.name)));
            sections.push(HardwareSection::new("ROMBox", rows));
        }
        sections
    }

    /// What's in a paged ROM page.
    pub fn rom_page_name(&self, page: u8) -> String {
        match page {
            8 | 9 => return "keyboard".into(),
            10 | 11 => return "BASIC".into(),
            _ => {}
        }
        if self.expansions.plus3.as_ref().is_some_and(|plus3| plus3.roms.iter().any(|rom| rom.page == page)) {
            return choose(page == 4, "ADFS (Plus 3)", "DFS (Plus 3)");
        }
        if let Some(rom_box) = &self.expansions.rom_box
            && let Some(socket) = rom_box.sockets.iter().find(|socket| socket.page == page)
        {
            return if socket.writable { "sideways RAM (ROMBox)".into() } else { format!("{} (ROMBox)", socket.name) };
        }
        if let Some(plus1) = &self.expansions.plus1 {
            let slot = |slot: usize, place: &str| match &plus1.slots[slot] {
                Some(cartridge) => format!("{} ({place} slot)", cartridge.name()),
                None => format!("{place} slot (empty)"),
            };
            match page {
                12 => return "Expansion ROM (Plus 1)".into(),
                0 | 1 => return slot(1, "rear"),
                2 | 3 => return slot(0, "front"),
                13 => return "cartridges' page 13".into(),
                _ => {}
            }
        }
        "nothing".into()
    }

    fn ula_state(&self) -> HardwareSection {
        let ula = &self.ula;
        let interrupts = |value: u8| {
            let names = ["", "", "display end", "RTC", "receive full", "transmit empty", "high tone"];
            let set: Vec<&str> = (2..7).filter(|bit| value & 1 << bit != 0).map(|bit: usize| names[bit]).collect();
            if set.is_empty() { "none".to_owned() } else { set.join(", ") }
        };
        let mode = (ula.screen_mode & 7) as usize;
        let description = [
            "640×256, 2 colours",
            "320×256, 4 colours",
            "160×256, 16 colours",
            "80 column text, 2 colours",
            "320×256, 2 colours",
            "160×256, 4 colours",
            "40 column text, 2 colours",
            "320×256, 2 colours",
        ][mode];
        let palette: Vec<String> = ula.palette.iter().map(|value| format!("{:02X}", !value)).collect();
        HardwareSection::new(
            "ULA",
            [
                ("Screen mode", format!("{mode} ({description})")),
                ("Screen start", format!("&{:04X}", ula.screen_start)),
                ("Beam", format!("line {}, cycle {}", ula.line, ula.h)),
                ("Next screen byte", format!("&{:04X}", ula.screen_address() & 0x7FFF)),
                ("Interrupt status", format!("&{0:02X} %{0:08b}", ula.status_register())),
                ("Pending", interrupts(ula.status)),
                ("Enabled", format!("&{:02X} {}", ula.enable, interrupts(ula.enable))),
                ("IRQ", choose(ula.irq(), "asserted", "—")),
                ("Power-on reset flag", choose(ula.power_on_reset, "set", "clear")),
                ("ROM page", format!("{} ({})", ula.rom_page, self.rom_page_name(ula.rom_page))),
                ("Palette (&FE08-&FE0F)", palette.join(" ")),
                ("Fields", ula.field_count.to_string()),
            ],
        )
    }

    fn ula_sound_and_tape_state(&self) -> HardwareSection {
        let ula = &self.ula;
        let comms = match ula.comms_mode {
            CommsMode::CassetteIn => "cassette input",
            CommsMode::Sound => "sound",
            CommsMode::CassetteOut => "cassette output",
            CommsMode::Unused => "unused (3)",
        };
        let tone = 1_000_000 / (32 * (ula.counter as i32 + 1));
        let sounding = if ula.comms_mode == CommsMode::Sound { ", sounding" } else { "" };
        HardwareSection::new(
            "ULA sound and cassette",
            [
                ("Mode (&FE07 b1-2)", comms.to_owned()),
                ("Counter (&FE06)", format!("&{:02X} ({tone}Hz tone){sounding}", ula.counter)),
                ("Cassette motor", choose(ula.motor_on, "on", "off")),
                ("Caps lock light", choose(ula.caps_lock_light, "on", "off")),
                ("Data (&FE04)", format!("&{:02X}", ula.data_shift)),
                (
                    "Tape",
                    self.tape.as_ref().map_or("none".into(), |tape| {
                        format!("{}s of {}s", tenths(tape.elapsed()), tenths(tape.duration()))
                    }),
                ),
            ],
        )
    }

    fn memory_state(&self) -> HardwareSection {
        let memory = self.configuration().memory;
        let upgrade = match memory {
            MemoryUpgrade::None => "none",
            MemoryUpgrade::Turbo => "Turbo board",
            MemoryUpgrade::MasterRAMBoardTurbo => "Master RAM Board (Turbo mode)",
            MemoryUpgrade::MasterRAMBoardShadow => "Master RAM Board (64K mode)",
        };
        let mut rows = vec![("Upgrade", upgrade.to_owned())];
        if memory != MemoryUpgrade::None {
            let shadowing = if self.shadowing { ", and shadowing the screen" } else { "" };
            rows.push(("Fast RAM", format!("below &{:04X}{shadowing}", self.fast_below)));
        }
        if memory.uses_master_ram_board() {
            rows.push(("Master RAM Board", choose(self.mrb_mapped, "switched in", "switched out (&FC7F b7)")));
        }
        HardwareSection::new("Memory", rows)
    }
}

/// E.g. "12.3".
fn tenths(value: f64) -> String {
    let t = (value * 10.0).round() as i64;
    format!("{}.{}", t / 10, t % 10)
}

fn plus1_state(plus1: &Plus1) -> HardwareSection {
    let slot = |slot: usize| plus1.slots[slot].as_ref().map_or("empty", |cartridge| cartridge.name()).to_owned();
    HardwareSection::new(
        "Plus 1",
        [
            ("Front slot (pages 2, 3)", slot(0)),
            ("Rear slot (pages 0, 1)", slot(1)),
            (
                "ADC result (&FC70)",
                format!("&{:02X}{}", plus1.adc_result, if plus1.adc_done { "" } else { ", converting" }),
            ),
            ("Analogue inputs", plus1.analogue.map(|value| value.to_string()).join(" ")),
            ("Fire buttons", plus1.fire.map(|down| choose(down, "1", "0")).join(" ")),
        ],
    )
}

fn plus3_state(plus3: &Plus3) -> HardwareSection {
    let fdc = &plus3.fdc;
    let selected = match fdc.selected_drive() {
        Some(drive) => format!(
            "drive {drive}, {} side, {} density",
            if fdc.is_side_upper() { "upper" } else { "lower" },
            if fdc.is_double_density() { "double" } else { "single" }
        ),
        None => "no drive".into(),
    };
    let mut rows = vec![
        ("Status".to_owned(), format!("&{0:02X} %{0:08b}", fdc.peek(0))),
        ("Track / sector / data".into(), format!("{} / {} / &{:02X}", fdc.peek(1), fdc.peek(2), fdc.peek(3))),
        ("INTRQ / DRQ (NMI)".into(), format!("{} / {}", fdc.intrq() as u8, fdc.drq() as u8)),
        ("Selected".into(), selected),
    ];
    for (number, drive) in fdc.drives.iter().enumerate() {
        let disc = if drive.disc().is_none() { "empty" } else { "disc in" };
        let motor = if drive.spinning() { "on" } else { "off" };
        rows.push((format!("Drive {number}"), format!("{disc}, track {}, motor {motor}", drive.track())));
    }
    HardwareSection::new("Plus 3 (WD1770)", rows)
}
