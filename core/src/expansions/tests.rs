//! The cartridges on their own. (In a machine, they're tested by Tests/ElkCoreTests too.)

use super::disc_cartridges::Model;
use super::*;
use crate::devices::DateParts;
use crate::devices::sd_card::{BLOCK_SIZE, Block, MemorySDCardStorage};
use crate::discs::disc::{Disc, ImageFormat};
use crate::machine::configuration::CartridgeKind;
use crate::test_support::{booted, rom};

const EVEN: Select = Select::ROM { qa: false };
const ODD: Select = Select::ROM { qa: true };

fn at(select: Select, offset: usize) -> CartridgeAccess {
    CartridgeAccess::new(select, offset)
}

fn fred(offset: usize) -> CartridgeAccess {
    at(Select::Fred, offset)
}

/// A DFS disc whose first sector is a pattern.
fn pattern_disc() -> Disc {
    let mut image = vec![0; 80 * 10 * 256];
    for (i, byte) in image.iter_mut().take(256).enumerate() {
        *byte = i as u8 ^ 0x5A;
    }
    Disc::from_image(&image, ImageFormat::Ssd).unwrap()
}

// MARK: Disc cartridges

/// Reads sector 0 of drive 0 by polling the cartridge's 1770, as AP34's DFS does, into &0A00.
#[rustfmt::skip]
fn read_sector(control: u8) -> Vec<u8> {
    vec![0x78,                          // SEI
         0xA9, control, 0x8D, 0xC0, 0xFC,  // LDA #control: STA &FCC0
         0xA9, 0x00, 0x8D, 0xC4, 0xFC,  // LDA #0: STA &FCC4 (restore)
         0xAD, 0xC4, 0xFC, 0x29, 0x01, 0xD0, 0xF9,  // wait while busy
         0xA9, 0x00, 0x8D, 0xC6, 0xFC,  // sector 0
         0xA0, 0x00,                    // LDY #0
         0xA9, 0x80, 0x8D, 0xC4, 0xFC,  // read sector
         0xAD, 0xC4, 0xFC,              // loop: LDA status
         0x4A, 0x90, 0x0C,              // LSR: BCC done (not busy)
         0x4A, 0x90, 0xF7,              // LSR: BCC loop (no DRQ)
         0xAD, 0xC7, 0xFC,              // LDA data
         0x99, 0x00, 0x0A,              // STA &A00,Y
         0xC8, 0xD0, 0xEE,              // INY: BNE loop
         0x58, 0x60]                    // done: CLI: RTS
}

#[test]
fn disc_cartridges_read_a_sector() {
    for (model, control) in [(Model::AP34, 0x29), (Model::Pegasus400, 0x09), (Model::SolidiskEFS, 0x29)] {
        let mut machine = booted(|c| {
            c.plus1 = true;
            c.cartridges = vec![Some(CartridgeKind::Disc { model, rom: vec![0xFF; 0x4000].into() }), None];
        });
        assert_eq!(machine.drives().len(), 2);
        machine.insert_disc(Some(pattern_disc()), 0).ok().unwrap();
        machine.call(&read_sector(control));
        let sector: Vec<u8> = (0..256).map(|i| machine.peek(0xA00 + i)).collect();
        assert_eq!(sector, (0..=255).map(|i| i ^ 0x5A).collect::<Vec<u8>>(), "{model:?}");
        assert!(machine.screen().contains('>'));
    }
}

#[test]
fn ram_in_the_even_page() {
    let mut cart = DiscCartridge::new(Model::Pegasus400, &[0x11; 0x8000]);
    cart.write(at(EVEN, 0x3800), 0x42);
    cart.write(at(EVEN, 0x37FF), 0x42);
    assert_eq!(cart.read(at(EVEN, 0x3800)), Some(0x42));
    assert_eq!(cart.read(at(EVEN, 0x37FF)), Some(0x11));
    assert_eq!(cart.read(at(ODD, 0x3800)), Some(0x11));
}

#[test]
fn pegasus_sends_drq_to_nmi_only_when_asked() {
    let mut cart = DiscCartridge::new(Model::Pegasus400, &[]);
    cart.fdc.drives[0].insert(Some(pattern_disc()));
    cart.write(fred(0xC0), 0x09);
    cart.write(fred(0xC4), 0x80);
    let saw_drq = (0..4_000_000).any(|_| {
        cart.fdc.tick();
        cart.fdc.drq()
    });
    assert!(saw_drq);
    assert!(!cart.nmi());
    cart.write(fred(0xC0), 0x19);
    assert_eq!(cart.nmi(), cart.fdc.drq());
}

// MARK: Banked cartridges

#[test]
fn mega_games_pages() {
    let mut image = vec![0; MegaGamesCartridge::SIZE];
    // Page 5 of each half: its number and the half.
    image[5 << 14] = 0x05;
    image[1 << 21 | 5 << 14] = 0x85;
    let mut cart = MegaGamesCartridge::new(&image);
    cart.write(fred(0x00), 5);
    // Control 0: the even page shows the upper half, the odd the lower.
    assert_eq!(cart.read(at(EVEN, 0)), Some(0x85));
    assert_eq!(cart.read(at(ODD, 0)), Some(0x05));
    // b2 set: b1 chooses the half for both.
    cart.write(fred(0x08), 0x04);
    assert_eq!(cart.read(at(EVEN, 0)), Some(0x05));
    cart.write(fred(0x08), 0x06);
    assert_eq!(cart.read(at(ODD, 0)), Some(0x85));
    // Writes go to the flash.
    cart.write(at(ODD, 1), 0x77);
    assert_eq!(cart.read(at(EVEN, 1)), Some(0x77));
    cart.reset();
    assert_eq!(cart.read(at(ODD, 0)), Some(0x00));
}

#[test]
fn stop_press_pages_and_ram() {
    let mut rom = vec![0; 0x10000];
    for page in 0..4 {
        rom[page << 14] = 0xA0 + page as u8;
    }
    let mut cart = StopPress64Cartridge::new(&rom);
    assert_eq!(cart.read(at(EVEN, 0)), Some(0xA0));
    cart.write(fred(0xFA), 3);
    assert_eq!(cart.read(fred(0xFA)), Some(3));
    assert_eq!(cart.read(at(EVEN, 0)), Some(0xA3));
    cart.write(at(ODD, 0x2005), 0x99);
    assert_eq!(cart.read(at(ODD, 0x0005)), Some(0x99));
}

// MARK: Click

#[test]
fn click_clock_pages_and_button() {
    let mut rom = vec![0; 0x8000];
    for page in 0..4 {
        rom[page << 13] = 0xC0 + page as u8;
    }
    let mut click = ClickCartridge::new(&rom, None, &DateParts { year: 2026, ..Default::default() });
    // The clock: this year, in BCD (register 9).
    click.write(fred(0xF8), 9);
    assert_eq!(click.read(fred(0xF9)), Some(0x26));
    // ROM page 2, RAM page 1.
    click.write(fred(0xFC), 0x06);
    assert_eq!(click.read(fred(0xFC)), Some(0x06));
    assert_eq!(click.read(at(ODD, 0)), Some(0xC2));
    click.write(at(EVEN, 0x2010), 0x5A);
    assert_eq!(click.ram[1 << 13 | 0x10], 0x5A);
    assert_eq!(click.read(at(EVEN, 0x2010)), Some(0x5A));
    // The ROM half can't be written.
    click.write(at(EVEN, 0x0010), 0x77);
    assert_eq!(click.read(at(EVEN, 0x0010)), Some(0));
    // Kept: the RAM's sent on once writes stop.
    click.write(at(EVEN, 0x2011), 0xA5);
    for _ in 0..60_000 {
        click.tick();
    }
    assert_eq!(click.changed.unwrap()[1 << 13 | 0x11], 0xA5);
    click.changed = None;
    // The button.
    assert!(!click.irq());
    click.button_down = true;
    assert!(click.irq());
}

/// Held down, the button keeps the CPU taking interrupts; let go, the machine carries on.
#[test]
fn button_interrupts_the_machine() {
    let mut machine = booted(|c| {
        c.plus1 = true;
        c.cartridges = vec![None, Some(CartridgeKind::Click { rom: vec![].into(), ram: None })];
    });
    let handler = u16::from_le_bytes([machine.peek(0xFFFE), machine.peek(0xFFFF)]);
    let mut interrupts = |button: bool| {
        machine.set_click_button(button);
        let mut last = 0;
        let mut count = 0;
        for _ in 0..40_000 {
            machine.run(1);
            let address = machine.instruction_address();
            count += (address == handler && last != handler) as usize;
            last = address;
        }
        count
    };
    let idle = interrupts(false);
    let held = interrupts(true);
    machine.set_click_button(false);
    machine.run_seconds(0.1);
    assert!(held > idle + 10, "idle {idle}, held {held}");
    machine.type_and_wait("PRINT 6*7\n");
    assert!(machine.screen().contains("        42"));
}

// MARK: The Tube

/// The Second Processor starts and sends its banner through register 1, which the host reads at &FCE1 when &FCE0's bit 7
/// says there's a byte.
#[test]
fn second_processor_sends_its_banner() {
    let mut tube = TubeCartridge::new(None, &rom("tube110.rom"));
    tube.reset(true);
    let mut text = String::new();
    for _ in 0..200_000 {
        tube.tick();
        if tube.read(fred(0xE0)).unwrap() & 0x80 != 0 {
            text.push(tube.read(fred(0xE1)).unwrap() as char);
        }
    }
    assert!(text.contains("Acorn TUBE 6502 64K"), "{text:?}");
}

/// Fitted in a Plus 1's slot, with no host ROM in page 13, the OS still starts; and a save state has the parasite in it.
#[test]
fn tube_cartridge_in_plus1() {
    let mut a = booted(|c| {
        c.plus1 = true;
        c.cartridges[0] = Some(CartridgeKind::Tube { host_rom: None });
    });
    assert!(a.screen().contains("BASIC"));
    let mut b = booted(|c| *c = a.configuration().clone());
    b.restore(&a.snapshot()).unwrap();
    a.run_seconds(1.0);
    b.run_seconds(1.0);
    let parasite = |machine: &crate::machine::Electron| match &machine.expansions.plus1.as_ref().unwrap().slots[0] {
        Some(Cartridge::Tube(tube)) => (tube.parasite.cpu.pc, format!("{:?}", tube.tube)),
        _ => panic!("no Tube"),
    };
    assert_eq!(parasite(&a), parasite(&b));
    assert_eq!(a.fingerprint(), b.fingerprint());
}

// MARK: SD cards

/// Sends bytes through the cartridge's port as MMFS does: write &FC80, wait while &FC81 says busy, read &FC80.
struct Port(ElkSDCartridge);

impl Port {
    fn send(&mut self, byte: u8) -> u8 {
        self.0.write(fred(0x80), byte);
        self.wait();
        self.0.read(fred(0x80)).unwrap()
    }

    /// Returns the microseconds it took.
    fn wait(&mut self) -> usize {
        let mut ticks = 0;
        while self.0.read(fred(0x81)).unwrap() & 1 != 0 {
            self.0.tick();
            ticks += 1;
        }
        ticks
    }

    /// A command, and its R1 (the first byte that isn't &FF).
    fn command(&mut self, index: u8, argument: u32, crc: u8) -> u8 {
        self.send(0xFF);
        self.send(0x40 | index);
        for byte in argument.to_be_bytes() {
            self.send(byte);
        }
        self.send(crc);
        (0..8).map(|_| self.send(0xFF)).find(|&reply| reply != 0xFF).unwrap_or(0xFF)
    }

    fn receive<const N: usize>(&mut self) -> [u8; N] {
        std::array::from_fn(|_| self.send(0xFF))
    }

    fn wait_for_token(&mut self) -> bool {
        (0..100).any(|_| self.send(0xFF) == 0xFE)
    }

    fn initialise(&mut self) {
        assert_eq!(self.command(0, 0, 0x95), 0x01);
        assert_eq!(self.command(8, 0x1AA, 0x87), 0x01);
        // R7's rest: the voltage and the check pattern.
        assert_eq!(self.receive(), [0, 0, 1, 0xAA]);
        assert_eq!(self.command(55, 0, 1), 0x01);
        assert_eq!(self.command(41, 0x4000_0000, 1), 0x00);
        assert_eq!(self.command(58, 0, 1), 0x00);
        // OCR: high capacity.
        assert_ne!(self.send(0xFF) & 0x40, 0);
    }

    fn block(&mut self, index: usize) -> Block {
        self.0.card.storage.as_mut().unwrap().read_block(index)
    }
}

fn card() -> Port {
    let mut bytes = vec![0; 4096 * BLOCK_SIZE];
    for (index, block) in bytes.as_chunks_mut::<BLOCK_SIZE>().0.iter_mut().enumerate() {
        block[0] = index as u8;
        block[BLOCK_SIZE - 1] = 0xEE;
    }
    let mut port = Port(ElkSDCartridge::new(&[], Some(Box::new(MemorySDCardStorage::new(bytes)))));
    port.initialise();
    port
}

#[test]
fn sd_card_initialises_and_reads() {
    let mut port = card();
    assert_eq!(port.command(17, 300, 1), 0x00);
    assert!(port.wait_for_token());
    let block: Block = port.receive();
    assert_eq!(block[0], 300u16 as u8);
    assert_eq!(block[511], 0xEE);
}

#[test]
fn sd_card_writes() {
    let mut port = card();
    assert_eq!(port.command(24, 7, 1), 0x00);
    port.send(0xFF);
    port.send(0xFE);
    let block: Block = std::array::from_fn(|i| i as u8 ^ 0x33);
    for byte in block {
        port.send(byte);
    }
    let _crc: [u8; 2] = port.receive();
    assert_eq!(port.send(0xFF) & 0x1F, 0x05); // accepted
    while port.send(0xFF) == 0x00 {}
    assert_eq!(port.block(7), block);
}

#[test]
fn sd_card_reads_several_blocks() {
    let mut port = card();
    assert_eq!(port.command(18, 10, 1), 0x00);
    for index in 10..13 {
        assert!(port.wait_for_token());
        let block: Block = port.receive();
        assert_eq!(block[0], index);
        let _crc: [u8; 2] = port.receive();
    }
    assert_eq!(port.command(12, 0, 1), 0x00);
}

#[test]
fn no_card_or_unknown_command() {
    let mut port = Port(ElkSDCartridge::new(&[], None));
    assert_eq!(port.command(0, 0, 0x95), 0x01);
    assert_ne!(port.command(17, 0, 1) & 0x04, 0);
    assert_eq!(card().command(42, 0, 1), 0x04);
}

#[test]
fn slow_clock_takes_longer() {
    let mut port = Port(ElkSDCartridge::new(&[], None));
    port.0.write(fred(0x80), 0xFF);
    let slow = port.wait();
    port.0.write(fred(0x81), 1);
    port.0.write(fred(0x80), 0xFF);
    let fast = port.wait();
    assert_eq!((slow, fast), (32, 2));
}
