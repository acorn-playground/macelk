//! Discs read, written and edited without a machine. (The controller's driven as DFS 2.26 and ADFS do it.)

use super::adfs_disc::ADFSDisc;
use super::blank_disc::BlankDisc;
use super::dfs_disc::DFSDisc;
use super::dfs_editing::DiscEditError;
use super::disc::{Disc, ImageFormat, Layout, ibm};
use super::disc_drive::DriveEvent;
use super::disc_preview;
use super::disc_volume::{Attributes, DiscVolume, Location, ReadError};
use super::inf_file::InfFile;
use super::mac_file::MacFile;
use super::wd1770::{ControlLayout, FDCVariant, WD1770, WD1770State, status};

/// Everything a good type II command leaves clear.
const ERRORS: u8 = 0x7D;

/// A 1770 with a DFS/ADFS-style NMI service: each data request moves a byte, the completion interrupt reads the status.
struct Host {
    fdc: WD1770,
    received: Vec<u8>,
    to_send: Vec<u8>,
    /// Ends a multi-sector read with a force interrupt after this many bytes, as the filing systems do.
    read_limit: Option<usize>,
    completion_status: Option<u8>,
    last_nmi: bool,
}

impl Host {
    fn new(variant: FDCVariant, disc: Disc) -> Self {
        let mut fdc = WD1770::new(variant);
        fdc.drives[0].insert(Some(disc));
        let mut host =
            Host { fdc, received: vec![], to_send: vec![], read_limit: None, completion_status: None, last_nmi: false };
        host.select(false, false);
        host
    }

    fn select(&mut self, upper: bool, double_density: bool) {
        let value = 0x21 | if upper { 0x04 } else { 0 } | if double_density { 0 } else { 0x08 };
        self.fdc.write_control(value, ControlLayout::Acorn1770);
    }

    fn step(&mut self) {
        self.fdc.tick();
        if self.fdc.nmi() && !self.last_nmi {
            if self.fdc.drq() {
                if self.to_send.is_empty() {
                    let byte = self.fdc.read(3);
                    self.received.push(byte);
                    if self.read_limit == Some(self.received.len()) {
                        self.fdc.write(0, 0xD0);
                    }
                } else {
                    let byte = self.to_send.remove(0);
                    self.fdc.write(3, byte);
                }
            } else {
                self.completion_status = Some(self.fdc.read(0));
            }
        }
        self.last_nmi = self.fdc.nmi();
    }

    /// Sends a command and runs until it's done; returns the final status.
    fn command(&mut self, command: u8) -> u8 {
        self.completion_status = None;
        self.fdc.write(0, command);
        for _ in 0..10_000_000 {
            if self.fdc.peek(0) & status::BUSY == 0 {
                break;
            }
            self.step();
        }
        self.completion_status.unwrap_or(self.fdc.peek(0))
    }

    fn seek(&mut self, track: u8, rate: u8) -> u8 {
        self.fdc.write(3, track);
        self.command(0x10 | rate)
    }

    fn read(&mut self, track: u8, sector: u8) -> (u8, Vec<u8>) {
        self.seek(track, 0);
        self.received.clear();
        self.fdc.write(2, sector);
        let status = self.command(0x80);
        (status, std::mem::take(&mut self.received))
    }

    fn write(&mut self, track: u8, sector: u8, data: &[u8], deleted: bool) -> u8 {
        self.seek(track, 0);
        self.to_send = data.to_vec();
        self.fdc.write(2, sector);
        let status = self.command(if deleted { 0xA1 } else { 0xA0 });
        self.to_send.clear();
        status
    }
}

fn pattern(count: usize, seed: usize) -> Vec<u8> {
    (0..count).map(|i| (i / 256 * 13 + i * 7 + seed) as u8).collect()
}

fn ssd() -> Disc {
    Disc::from_ssd(&pattern(80 * 2560, 1), Layout::Contiguous).unwrap()
}

#[test]
fn images_come_back_as_they_went_in() {
    for (format, size) in [
        (ImageFormat::Ssd, 80 * 2560),
        (ImageFormat::Dsd, 160 * 2560),
        (ImageFormat::Adf, 80 * 4096),
        (ImageFormat::Adl, 160 * 4096),
        (ImageFormat::Img, 160 * 5 * 1024),
        (ImageFormat::Dos, 160 * 9 * 512),
    ] {
        let image = pattern(size, 3);
        let disc = Disc::from_image(&image, format).unwrap();
        assert!(disc.to_image(format).unwrap() == image, "{format:?}");
        // And through a save state.
        let mut bytes = Vec::new();
        plist::to_writer_binary(&mut bytes, &disc.state()).unwrap();
        let state = plist::from_bytes(&bytes).unwrap();
        assert!(Disc::from_state(&state).to_image(format).unwrap() == image, "{format:?} restored");
    }
}

#[test]
fn seeks_at_the_commands_step_rate() {
    use FDCVariant::*;
    for (variant, rate, step_ms) in [(WD1770, 0, 6), (WD1770, 1, 12), (WD1770, 3, 30), (WD1772, 2, 2), (WD1772, 3, 3)] {
        let mut host = Host::new(variant, ssd());
        host.command(0x00);
        host.fdc.drives[0].take_events();
        let start = host.fdc.time();
        host.seek(10, rate);
        // Steps, then 32us to completion.
        assert_eq!(host.fdc.time() - start, 10 * step_ms * 1000 + 32, "{variant:?} rate {rate}");
        assert_eq!(host.fdc.drives[0].track(), 10);
        assert_eq!(
            host.fdc.drives[0].take_events(),
            [DriveEvent::SeekStart { steps: 10, step_ms }, DriveEvent::SeekEnd { steps: 10 }]
        );
    }
}

#[test]
fn restore_finds_track_zero() {
    let mut host = Host::new(FDCVariant::WD1770, ssd());
    // The first command spins the motor up: 6 index pulses.
    host.seek(5, 0);
    assert!(host.fdc.time() > 1_000_000);
    assert_eq!((host.fdc.drives[0].track(), host.fdc.peek(1)), (5, 5));
    let result = host.command(0x00);
    assert_eq!((host.fdc.drives[0].track(), host.fdc.peek(1)), (0, 0));
    assert_eq!(result & (status::TYPE_I_TRACK0 | status::MOTOR_ON), status::TYPE_I_TRACK0 | status::MOTOR_ON);
    assert!(!host.fdc.intrq(), "status read clears INTRQ");
}

#[test]
fn reads_single_and_double_density() {
    let image = pattern(80 * 2560, 1);
    let mut host = Host::new(FDCVariant::WD1770, ssd());
    for (track, sector) in [(0, 0), (1, 9), (7, 3), (79, 5)] {
        let start = track * 2560 + sector * 256;
        let (result, data) = host.read(track as u8, sector as u8);
        assert_eq!(result & ERRORS, 0, "track {track} sector {sector}");
        assert_eq!(data, image[start..start + 256], "track {track} sector {sector}");
    }
    let (result, _) = host.read(3, 12);
    assert_ne!(result & status::RECORD_NOT_FOUND, 0);

    let image = pattern(160 * 4096, 2);
    let mut host = Host::new(FDCVariant::WD1770, Disc::from_image(&image, ImageFormat::Adl).unwrap());
    for (track, side) in [(0, 0), (3, 1), (40, 0), (79, 1)] {
        host.select(side == 1, true);
        host.seek(track as u8, 0);
        host.received.clear();
        host.read_limit = Some(4096);
        host.fdc.write(2, 0);
        assert_eq!(host.command(0x90) & ERRORS, 0);
        let start = (track * 2 + side) * 4096;
        assert!(host.received == image[start..start + 4096], "track {track} side {side}");
    }
}

#[test]
fn writes_then_reads_back() {
    let mut host = Host::new(FDCVariant::WD1770, ssd());
    let data = pattern(256, 99);
    assert_eq!(host.write(1, 8, &data, false) & ERRORS, 0);
    // The track's written once it's gone round.
    assert!(!host.fdc.drives[0].disc_mut().unwrap().take_written());
    assert_eq!(host.read(1, 8).1, data);
    assert!(host.fdc.drives[0].disc_mut().unwrap().take_written());
    assert_eq!(host.write(3, 4, &data, true) & ERRORS, 0);
    let (result, read) = host.read(3, 4);
    assert_ne!(result & status::DELETED_MARK, 0);
    assert_eq!(read, data);

    let disc = host.fdc.drives[0].insert(None).unwrap();
    assert!(disc.is_modified());
    let mut expected = pattern(80 * 2560, 1);
    expected[2560 + 8 * 256..2560 + 9 * 256].copy_from_slice(&data);
    expected[3 * 2560 + 4 * 256..3 * 2560 + 5 * 256].copy_from_slice(&data);
    assert!(disc.to_ssd_or_dsd(true).unwrap() == expected);
}

#[test]
fn a_protected_disc_refuses_writes() {
    let mut disc = ssd();
    disc.write_protected = true;
    let mut host = Host::new(FDCVariant::WD1770, disc);
    assert_ne!(host.write(0, 0, &pattern(256, 5), false) & status::WRITE_PROTECTED, 0);
    assert!(!host.fdc.drives[0].disc().unwrap().is_modified());
}

/// A track formatted with write track, as a formatter would, then read.
#[test]
fn formats_a_track() {
    let mut track = vec![0xFF; 40];
    for sector in 0..10 {
        track.extend([0; 6]);
        track.extend([0xFE, 2, 0, sector, 1, 0xF7]);
        track.extend([0xFF; 11]);
        track.extend([0; 6]);
        track.push(0xFB);
        track.extend([sector ^ 0xA5; 256]);
        track.push(0xF7);
        track.extend([0xFF; 20]);
    }
    track.resize(4000, 0xFF);
    let mut host = Host::new(FDCVariant::WD1770, Disc::default());
    host.seek(2, 0);
    host.to_send = track;
    assert_eq!(host.command(0xF0) & ERRORS, 0);
    host.to_send.clear();
    for sector in 0..10 {
        assert_eq!(host.read(2, sector).1, [sector ^ 0xA5; 256], "sector {sector}");
    }
    let sectors = host.fdc.drives[0].disc().unwrap().sectors(false, 2);
    assert_eq!(sectors.len(), 10);
}

/// A controller saved mid-command goes on as the original does.
#[test]
fn state_survives_mid_command() {
    let mut a = Host::new(FDCVariant::WD1770, ssd());
    a.seek(4, 0);
    a.fdc.write(2, 6);
    a.fdc.write(0, 0x80);
    while a.received.len() < 100 {
        a.step();
    }
    let mut bytes = Vec::new();
    plist::to_writer_binary(&mut bytes, &a.fdc.state()).unwrap();
    let state: WD1770State = plist::from_bytes(&bytes).unwrap();
    assert!(state == a.fdc.state());
    let mut b = Host::new(FDCVariant::WD1770, Disc::default());
    assert!(b.fdc.restore(&state));
    assert!(!WD1770::new(FDCVariant::WD1772).restore(&state));
    (b.received, b.last_nmi) = (a.received.clone(), a.last_nmi);
    for _ in 0..30_000 {
        a.step();
        b.step();
    }
    assert_eq!(a.received.len(), 256);
    assert_eq!((a.received, a.completion_status), (b.received, b.completion_status));
    assert!(a.fdc.state() == b.fdc.state());
}

#[test]
fn mfm_and_fm_encodings_round_trip() {
    for data in 0..=255 {
        let fm = ibm::fm_from_2us_pulses(ibm::fm_to_2us_pulses(0xC7, data));
        assert_eq!((fm.clocks, fm.data, fm.iffy), (0xC7, data, false));
        for last_bit in [false, true] {
            assert_eq!(ibm::mfm_from_2us_pulses(ibm::mfm_to_2us_pulses(last_bit, data).1), data);
        }
    }
}

#[test]
fn dfs_saves_deletes_and_renames() {
    let mut side = DFSDisc::new(BlankDisc::Dfs80.image("EDITS")).unwrap();
    side.save('$', "ONE", 0x1900, 0x8023, &pattern(600, 1), false).unwrap();
    side.save('W', "TWO", 0xFFFF_3000, 0xFFFF_3000, &pattern(300, 2), true).unwrap();
    side.save('$', "THREE", 0x2_0000, 0, &pattern(10, 3), false).unwrap();
    let mut side = DFSDisc::new(side.image()).unwrap();
    assert_eq!(side.files.len(), 3);
    let two = side.file_named("W.TWO").unwrap().clone();
    assert!(two.load_address == 0xFFFF_3000 && two.locked && side.contents(&two) == pattern(300, 2));
    assert_eq!(side.file_named("three").unwrap().load_address, 0x2_0000);
    assert_eq!(side.free_sectors(), 800 - 2 - 3 - 2 - 1);

    assert_eq!(side.delete(&two), Err(DiscEditError::Locked("W.TWO".into())));
    side.update(&two, 0x3000, 0x3000, false).unwrap();
    side.rename(&two, '$', "DUO").unwrap();
    let (one, three) = (side.file_named("ONE").unwrap().clone(), side.file_named("THREE").unwrap().clone());
    side.delete(&one).unwrap();
    assert_eq!(side.rename(&three, '$', "duo"), Err(DiscEditError::FileExists("$.duo".into())));
    let side = DFSDisc::new(side.image()).unwrap();
    assert_eq!(side.contents(side.file_named("DUO").unwrap()), pattern(300, 2));
    assert_eq!((side.title(), side.files.len()), ("EDITS", 2));
}

#[test]
fn dfs_fills_gaps_then_compacts() {
    let mut side = DFSDisc::new(BlankDisc::Dfs40.image("")).unwrap();
    // 398 sectors free: 2-sector files, then every other one freed, leaves only 2-sector gaps.
    for n in 0..31 {
        side.save('$', &format!("F{n}"), 0, 0, &pattern(512, n), false).unwrap();
    }
    assert_eq!(side.save('$', "MORE", 0, 0, &[], false), Err(DiscEditError::CatalogueFull));
    for n in (0..31).step_by(2) {
        let file = side.file_named(&format!("F{n}")).unwrap().clone();
        side.delete(&file).unwrap();
    }
    side.save('$', "SMALL", 0, 0, &pattern(10, 99), false).unwrap();
    assert_eq!(side.file_named("SMALL").unwrap().start_sector, 2);
    let big = pattern((side.free_sectors() - 1) * 256, 7);
    side.save('$', "BIG", 0, 0, &big, false).unwrap();
    let mut side = DFSDisc::new(side.image()).unwrap();
    for n in (1..31).step_by(2) {
        assert_eq!(side.contents(side.file_named(&format!("F{n}")).unwrap()), pattern(512, n));
    }
    assert_eq!(side.contents(side.file_named("BIG").unwrap()), big);
    assert_eq!(side.save('$', "HUGE", 0, 0, &[0; 512], false), Err(DiscEditError::DiscFull));
}

#[test]
fn adfs_saves_deletes_renames_and_nests() {
    const ROOT: usize = ADFSDisc::ROOT_SECTOR;
    let mut disc = ADFSDisc::new(&BlankDisc::AdfsM.image("Edits")).unwrap();
    let free = disc.free_sectors();
    assert_eq!(free, 1280 - 7);
    disc.save(ROOT, "Zebra", 0xFFFF_1900, 0xFFFF_8023, &pattern(1000, 1), false).unwrap();
    disc.create_directory(ROOT, "Games").unwrap();
    let games = disc.directory(ROOT).unwrap().entries[0].clone();
    disc.save(games.start_sector, "Elite", 0, 0, &pattern(20000, 2), false).unwrap();
    let mut disc = ADFSDisc::new(&disc.image()).unwrap();

    let root = disc.directory(ROOT).unwrap();
    assert_eq!(root.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Games", "Zebra"]);
    assert_eq!(root.title, "Edits");
    let sub = disc.directory(games.start_sector).unwrap();
    assert_eq!((sub.name.as_str(), sub.parent), ("Games", ROOT));
    assert_eq!(disc.contents(&sub.entries[0]), pattern(20000, 2));
    assert_eq!(disc.free_sectors(), free - 4 - 5 - 79);

    assert_eq!(disc.delete(&games, ROOT), Err(DiscEditError::Locked("Games".into())));
    disc.update(&games, ROOT, 0, 0, false).unwrap();
    assert_eq!(disc.delete(&games, ROOT), Err(DiscEditError::DirectoryNotEmpty("Games".into())));
    disc.delete(&sub.entries[0], games.start_sector).unwrap();
    disc.delete(&games, ROOT).unwrap();
    disc.rename(&root.entries[1], ROOT, "Aardvark").unwrap();
    disc.change_disc_id();
    let disc = ADFSDisc::new(&disc.image()).unwrap();
    let entries = disc.directory(ROOT).unwrap().entries;
    assert_eq!((entries.len(), entries[0].name.as_str()), (1, "Aardvark"));
    assert_eq!(disc.free_sectors(), free - 4);
}

#[test]
fn volumes_say_what_they_hold() {
    for kind in BlankDisc::ALL {
        let disc = Disc::from_image(&kind.image("Title"), kind.format()).unwrap();
        let volume = DiscVolume::new(&disc).unwrap();
        assert_eq!((volume.is_adfs(), volume.title(0).as_str()), (kind.is_adfs(), "Title"), "{kind:?}");
        assert_eq!(volume.format(), kind.format());
    }
    let dos = Disc::from_image(&vec![0; 160 * 9 * 512], ImageFormat::Dos).unwrap();
    assert_eq!(DiscVolume::new(&dos), Err(ReadError::Unrecognised));
}

#[test]
fn folders_go_on_adfs_discs() {
    let inf = MacFile::new("x", b"1".to_vec(), Some("$.PROG FF1900 FF8023 1 L"), true).unwrap();
    assert_eq!((inf.name.as_str(), inf.attributes.load_address, inf.attributes.locked), ("PROG", 0xFFFF_1900, true));
    let basic = MacFile::new("hello world.bas", b"10PRINT\n".to_vec(), None, true).unwrap();
    assert_eq!((basic.name.as_str(), basic.attributes.execution_address), ("hello_worl", 0xFFFF_8023));
    let text = MacFile::new("W.NOTES", b"a\r\nb\nc".to_vec(), None, false).unwrap();
    assert_eq!(text.name, "W.NOTES");
    let text = MacFile::new("read.txt", b"a\r\nb\nc".to_vec(), None, true).unwrap();
    assert_eq!(text.contents.as_deref(), Some(&b"a\rb\rc"[..]));

    let mut volume = DiscVolume::Adfs(ADFSDisc::new(&BlankDisc::AdfsL.image("Work")).unwrap());
    let folder = MacFile::folder("Stuff", vec![basic, MacFile::folder("Inner", vec![text])]);
    folder.add_to(&mut volume, Location::default()).unwrap();
    // Again, into the directories there now.
    folder.add_to(&mut volume, Location::default()).unwrap();
    let html = disc_preview::html(&volume.image(), "work.adl");
    for text in ["<h1>Work</h1>", "<h2>$.Stuff</h2>", "<h2>$.Stuff.Inner</h2>", "FFFF1900", "📁 Inner", "1 file"] {
        assert!(html.contains(text), "{text}");
    }
    assert!(disc_preview::html(&[0; 2048], "blank.ssd").contains("isn’t formatted"));
    assert!(disc_preview::html(&[0; 204_800], "dos.img").contains("<p class=dim>200 KB</p>"));
}

#[test]
fn dfs_volume_names_have_directories() {
    let mut volume = DiscVolume::Dfs(vec![DFSDisc::new(BlankDisc::Dfs80.image("")).unwrap()]);
    let attributes = Attributes { load_address: 0xFFFF_1900, execution_address: 0x8023, locked: true };
    volume.save(Location::default(), "W.DATA", &attributes, b"hello").unwrap();
    let items = volume.items(Location::default()).unwrap();
    assert_eq!((items[0].name.as_str(), items[0].access.as_str()), ("W.DATA", "L"));
    assert_eq!(volume.contents(&items[0], Location::default()), b"hello");
    assert!(volume.create_directory(Location::default(), "Dir").is_err());
}

#[test]
fn inf_files_read_and_write() {
    let a = InfFile::parse("$.ELITE   FF1900 FF8023 001234 L CRC=ABCD\n").unwrap();
    assert_eq!((a.load_address, a.execution_address), (0xFFFF_1900, 0xFFFF_8023));
    assert_eq!((a.name.as_str(), a.length, a.locked), ("$.ELITE", Some(0x1234), true));
    let b = InfFile::parse("Loader 00003000 00003000 Locked").unwrap();
    assert!(b.load_address == 0x3000 && b.length.is_none() && b.locked);
    assert_eq!(InfFile::parse("  \n"), None);
    let text = "$.PROG    FFFF1900 FFFF8023 0000012C L\n";
    assert_eq!(InfFile::parse(text).unwrap().text(), text);
}
