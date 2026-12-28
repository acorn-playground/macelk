//! The whole machine, running the real OS. (Tests/ElkCoreTests has many more, through the Swift API.)

use std::sync::{Arc, Mutex};

use super::configuration::{CartridgeKind, DiscFilingSystem, JoystickInterface, MemoryUpgrade};
use super::ula::CommsMode;
use super::{Configuration, Electron, ElkKey};
use crate::audio::SampleRing;
use crate::debug::debugger::kind;
use crate::debug::{Breakpoint, DebugSnapshot, DebugView, RunCommand, StopReason};
use crate::devices::DateParts;
use crate::discs::blank_disc::BlankDisc;
use crate::discs::disc::Disc;
use crate::expansions::disc_cartridges::Model;
use crate::expansions::rom_box::Socket;
use crate::state::SaveStateFile;
use crate::tape::uef;
use crate::test_support::{booted, configuration, resource};
use crate::video::TVOutput;

const NOW: DateParts = DateParts { year: 2026, month: 12, day: 28, weekday: 2, hour: 12, minute: 0, second: 0 };

fn blank_adfs(title: &str) -> Disc {
    Disc::from_image(&BlankDisc::AdfsM.image(title), BlankDisc::AdfsM.format()).unwrap()
}

fn saved_and_loaded(machine: &Electron) -> Electron {
    let created = plist::Date::from(std::time::SystemTime::UNIX_EPOCH);
    let data = SaveStateFile::new(machine, created).data().unwrap();
    SaveStateFile::read(&data).unwrap().make_machine(&NOW).unwrap()
}

#[test]
fn boots_to_basic_and_runs_it() {
    let mut machine = booted(|_| {});
    let text = machine.screen_text();
    assert!(text.iter().any(|line| line.starts_with("Acorn Electron")));
    assert!(text.iter().any(|line| line == "BASIC") && text.iter().any(|line| line == ">"));
    machine.type_and_wait("PRINT 6*7\n");
    assert!(machine.screen().contains("        42"));
    assert!(machine.ula.caps_lock_light());
    machine.type_and_wait("PRINT \"aBc\"\n");
    assert!(machine.screen_text().iter().any(|line| line == "aBc"));
}

#[test]
fn pastes_and_captures() {
    let mut machine = booted(|_| {});
    machine.set_capture_output(true);
    machine.paste("10 PRINT \"PASTED\"\nRUN\n");
    while machine.is_pasting() {
        machine.run_seconds(0.1);
    }
    machine.run_until_idle(60.0);
    assert!(machine.screen_text().iter().any(|line| line == "PASTED"));
    assert!(String::from_utf8_lossy(machine.captured_output()).contains("PASTED\n\r"));
}

#[test]
fn shows_every_mode() {
    let mut machine = booted(|_| {});
    let tv = Arc::new(Mutex::new(TVOutput::default()));
    machine.tv = Some(tv.clone());
    for mode in 0..7 {
        machine.type_and_wait(&format!("MODE {mode}\nPRINT \"MODE\";{mode}\n"));
        assert_eq!(machine.ula.screen_mode(), mode);
        assert!(machine.screen_text().contains(&format!("MODE{mode}")), "{}", machine.screen());
    }
    machine.type_and_wait("MODE 1\nCOLOUR 1:PRINT \"RRRR\";:COLOUR 2:PRINT \"YYYY\"\n");
    machine.run_seconds(0.1);
    let tv = tv.lock().unwrap();
    for colour in [0xFF0000, 0xFFFF00, 0xFFFFFF] {
        assert!(tv.last_frame().contains(&colour), "no {colour:06X}");
    }
}

#[test]
fn sound_pitch() {
    let mut machine = booted(|_| {});
    let ring = Arc::new(SampleRing::new(48_000 * 4));
    machine.attach_audio(48_000, ring.clone());
    machine.type_text("SOUND 1,-15,53,40\n");
    let counter = (0..40).find_map(|_| {
        machine.run_seconds(0.05);
        (machine.ula.comms_mode() == CommsMode::Sound).then(|| machine.ula.counter())
    });
    let hertz = 1_000_000.0 / (32.0 * (counter.unwrap() as f64 + 1.0));
    assert!((hertz - 261.6).abs() < 261.6 * 0.03, "{hertz}Hz");
    let mut samples = vec![0.0; ring.count()];
    ring.read(&mut samples);
    assert!(samples.iter().any(|sample| sample.abs() > 0.1));
}

#[test]
fn memory_upgrades_are_faster() {
    for upgrade in MemoryUpgrade::ALL {
        let mut machine = booted(|c| c.memory = upgrade);
        machine.type_and_wait("MODE 0\nT%=TIME:FOR I%=1 TO 2000:NEXT:PRINT \"T=\";TIME-T%\n");
        let line = machine.screen_text().into_iter().rfind(|line| line.starts_with("T=")).unwrap();
        let time: i64 = line[2..].parse().unwrap();
        assert!(if upgrade == MemoryUpgrade::None { time > 80 } else { time < 50 }, "{upgrade:?}: {time}");
    }
}

#[test]
fn plus3_saves_and_loads() {
    let mut machine = booted(|c| c.plus3 = Some(DiscFilingSystem::ADFS));
    machine.insert_disc(Some(blank_adfs("Test")), 0).ok().unwrap();
    machine.type_and_wait("*MOUNT\n");
    machine.type_and_wait("10 PRINT \"SAVED ON ADFS\"\nSAVE \"PROG\"\nNEW\nLOAD \"PROG\"\nRUN\n*CAT\n");
    assert!(machine.screen().contains("SAVED ON ADFS"), "{}", machine.screen());
    assert!(machine.screen().contains("PROG"));
    assert!(machine.drive_mut(0).unwrap().disc_mut().unwrap().take_written());
}

/// A restored machine carries on exactly as the original does, with every expansion busy.
#[test]
fn restored_machine_continues_exactly() {
    let mut a = booted(|c| {
        c.plus1 = true;
        c.cartridges = vec![Some(CartridgeKind::SoundExpansion {}), Some(CartridgeKind::QuarterMegRAM {})];
        c.plus3 = Some(DiscFilingSystem::ADFSAndDFS);
        c.memory = MemoryUpgrade::Turbo;
        c.rom_box = vec![Socket::ram(6)];
        c.joystick_interface = Some(JoystickInterface::FirstByte);
    });
    a.insert_disc(Some(blank_adfs("State")), 0).ok().unwrap();
    a.type_text("10 PRINT ADVAL(1)\n20 GOTO 10\nSAVE \"P\"\n*CAT\nRUN\n");
    a.run_seconds(3.3);
    let mut b = saved_and_loaded(&a);
    assert!(a.fingerprint() == b.fingerprint());
    a.run_seconds(2.0);
    b.run_seconds(2.0);
    assert!(a.fingerprint() == b.fingerprint());
    assert_eq!(a.screen(), b.screen());
}

/// Every kind of cartridge, gaps included, as Swift's PropertyListEncoder has them.
#[test]
fn configurations_are_saved() {
    let image = || vec![1, 2, 3].into();
    let mut c = configuration(|_| {});
    c.cartridges = vec![
        None,
        Some(CartridgeKind::ROM { name: "Game".into(), lower: Some(image()), upper: None }),
        Some(CartridgeKind::SoundExpansion {}),
        Some(CartridgeKind::BatteryBackedRAM { contents: Some(image()) }),
        Some(CartridgeKind::QuarterMegRAM {}),
        Some(CartridgeKind::Tube { host_rom: Some(image()) }),
        Some(CartridgeKind::Tube { host_rom: None }),
        Some(CartridgeKind::Disc { model: Model::SolidiskEFS, rom: image() }),
        Some(CartridgeKind::MegaGames { image: image() }),
        Some(CartridgeKind::StopPress64 { rom: image() }),
        Some(CartridgeKind::Click { rom: image(), ram: Some(image()) }),
        Some(CartridgeKind::ElkSD { rom: image() }),
    ];
    c.rom_box = vec![Socket::ram(6), Socket::rom(5, "A ROM", &[7; 0x2000])];
    c.plus3 = Some(DiscFilingSystem::ADFSAndDFS);
    let mut data = Vec::new();
    plist::to_writer_binary(&mut data, &c).unwrap();
    assert!(plist::from_bytes::<Configuration>(&data).unwrap() == c);
    let value: plist::Value = plist::from_bytes(&data).unwrap();
    let cartridges = value.as_dictionary().unwrap()["cartridges"].as_array().unwrap();
    assert_eq!(cartridges[0].as_string(), Some("$null"));
    let disc = cartridges[7].as_dictionary().unwrap()["disc"].as_dictionary().unwrap();
    assert_eq!(disc["_0"].as_string(), Some("solidiskEFS"));
    assert_eq!(disc["rom"].as_array().unwrap().len(), 3);
    for (model, name) in Model::ALL.iter().zip(["ap34", "pegasus400", "solidiskEFS"]) {
        assert_eq!(plist::to_value(model).unwrap().as_string(), Some(name));
    }
    for (memory, name) in
        MemoryUpgrade::ALL.iter().zip(["none", "turbo", "masterRAMBoardTurbo", "masterRAMBoardShadow"])
    {
        assert_eq!(plist::to_value(memory).unwrap().as_string(), Some(name));
    }
}

#[test]
fn damaged_states_are_refused() {
    let machine = booted(|_| {});
    let created = plist::Date::from(std::time::SystemTime::UNIX_EPOCH);
    let data = SaveStateFile::new(&machine, created).portable_data().unwrap();
    assert!(SaveStateFile::read(&data).is_ok());
    assert!(SaveStateFile::read(&data[..data.len() / 2]).is_err());
    assert!(SaveStateFile::read(b"nonsense").is_err());
    let mut other = booted(|c| c.plus1 = true);
    assert!(other.restore(&machine.snapshot()).is_err());
}

#[test]
fn loads_from_tape_even_restored() {
    let mut a = booted(|_| {});
    a.insert_tape(Some(uef::tape(&resource("tapes/pugwash.uef")).unwrap()));
    a.type_text("CHAIN\"\"\n");
    a.run_seconds(8.0);
    let mut b = saved_and_loaded(&a);
    a.run_seconds(22.0);
    b.run_seconds(22.0);
    assert!(b.screen().contains("Pugwash Tune"));
    assert!(a.fingerprint() == b.fingerprint());
}

/// Rewinding replays to exactly the state the machine was in, keys pressed live included.
#[test]
fn rewind_returns_to_an_earlier_state() {
    let mut m = booted(|_| {});
    m.enable_rewind(10.0, 0.25);
    m.run_seconds(0.3);
    for key in [ElkKey::A, ElkKey::B, ElkKey::C] {
        for down in [true, false] {
            m.set_key(key, down);
            m.run_seconds(0.05);
        }
    }
    let target = m.cycles();
    let expected = m.fingerprint();
    m.run_seconds(1.1);
    m.set_key(ElkKey::D, true);
    m.run_seconds(0.1);
    assert!(m.fingerprint() != expected);
    m.seek(target).unwrap();
    assert!(m.fingerprint() == expected);
    assert!(m.seek(0).is_err());
}

#[test]
fn breakpoints_and_steps() {
    let mut m = booted(|_| {});
    // LDX #0: INX: STX &70: CPX #10: BNE INX: RTS
    m.load(&[0xA2, 0x00, 0xE8, 0x86, 0x70, 0xE0, 0x0A, 0xD0, 0xF9, 0x60], 0x900);
    m.type_text("CALL &900\n");
    let condition = Some("X == 7 && [&70] == 6".to_owned());
    let b = m.add_breakpoint(&Breakpoint { condition, ..Breakpoint::new(kind::EXECUTE, 0x903) }).unwrap();
    let stop = StopReason::Breakpoint { id: b.id, address: 0x903, kind: kind::EXECUTE };
    assert_eq!(m.debug_run(RunCommand::Continue, 4_000_000), Some(stop));
    assert_eq!((m.cpu.x, m.run(1000)), (7, 0));
    let write = m.add_breakpoint(&Breakpoint::new(kind::WRITE, 0x70)).unwrap();
    m.set_tracing(10);
    let stop = StopReason::Breakpoint { id: write.id, address: 0x70, kind: kind::WRITE };
    assert_eq!(m.debug_run(RunCommand::Continue, 100), Some(stop));
    assert_eq!(m.peek(0x70), 7);
    assert_eq!(m.debug_run(RunCommand::StepInto, 100), Some(StopReason::Stepped));
    assert_eq!(m.instruction_address(), 0x905);
    assert_eq!(m.debugger().unwrap().trace().last(2)[0].pc, 0x905);
    let snapshot = DebugSnapshot::new(&mut m, &DebugView::default());
    assert!(snapshot.disassembly.iter().any(|line| line.is_pc && line.address == 0x905 && line.text == "CPX #$0A"));
    m.set_tracing(0);
    m.remove_all_breakpoints();
    assert!(!m.debug_hooks, "nothing to watch: the hooks are off");
    m.debug_resume();
    assert!(m.run_until_idle(5.0));
    assert!(m.add_breakpoint(&Breakpoint { condition: Some("X ==".into()), ..b }).is_err());
}
