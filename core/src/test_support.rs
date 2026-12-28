//! What the unit tests share.

use std::path::PathBuf;

use crate::devices::DateParts;
use crate::machine::configuration::ROMSet;
use crate::machine::{Configuration, Electron};

/// The tests' resources, which are the Swift tests' too.
pub fn resources() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../Tests/ElkCoreTests/Resources"))
}

/// Loads a file from the tests' Resources folder.
pub fn resource(path: &str) -> Vec<u8> {
    let path = resources().join(path);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A ROM that comes with MacElk.
pub fn rom(name: &str) -> Vec<u8> {
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../Sources/ElkROMs/ROMs")).join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A configuration with everything the machine and its expansions might want.
pub fn configuration(configure: impl FnOnce(&mut Configuration)) -> Configuration {
    let mut configuration = Configuration::new(ROMSet {
        os: rom("os100.rom").into(),
        basic: rom("basic2.rom").into(),
        plus1: Some(rom("plus1-100.rom").into()),
        adfs: Some(rom("adfs100.rom").into()),
        dfs: Some(rom("acp-dfs220.rom").into()),
        mrb_os: Some(rom("mrb-os300.rom").into()),
        sound_expansion: Some(rom("css-sound-expansion-300.rom").into()),
        tube_client: Some(rom("tube110.rom").into()),
    });
    configure(&mut configuration);
    configuration
}

/// An Electron, started up to the BASIC prompt.
pub fn booted(configure: impl FnOnce(&mut Configuration)) -> Electron {
    let mut machine = Electron::new(configuration(configure), &DateParts::default());
    assert!(machine.run_until_idle(10.0), "didn't start");
    machine
}

impl Electron {
    /// Types `text`, then waits for the machine to be idle again.
    pub fn type_and_wait(&mut self, text: &str) {
        self.type_text(text);
        self.run_until_idle(20.0);
    }

    pub fn screen(&self) -> String {
        self.screen_text().join("\n")
    }

    /// Runs machine code at &0900 (from BASIC, with CALL).
    pub fn call(&mut self, code: &[u8]) {
        self.load(code, 0x900);
        self.type_and_wait("CALL &900\n");
    }

    /// What the machine looks like, to compare two that should be identical.
    pub fn fingerprint(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..0x8000).map(|a| self.peek_screen(a)).collect();
        bytes.extend((0..0x8000).map(|a| self.peek(a)));
        let cpu = &self.cpu;
        bytes.extend([cpu.a, cpu.x, cpu.y, cpu.s]);
        bytes.extend(cpu.pc.to_le_bytes());
        bytes.extend(self.cycles().to_le_bytes());
        bytes
    }
}
