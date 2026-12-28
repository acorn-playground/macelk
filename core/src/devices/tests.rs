use super::mc6850::status;
use super::tube::flag;
use super::{DateParts, MC6850, MC146818, Tube, UPD7002, VIA6522};

/// An 8N1 frame's bits.
fn frame(byte: u8) -> Vec<bool> {
    let mut bits = vec![false];
    bits.extend((0..8).map(|bit| byte >> bit & 1 != 0));
    bits.push(true);
    bits
}

/// /16, 8N1, with the receive interrupt on: the OS's cassette read.
fn acia() -> MC6850 {
    let mut acia = MC6850::default();
    acia.write(0, 0x03);
    acia.write(0, 0x95);
    acia
}

#[test]
fn the_acia_receives_frames() {
    let mut acia = acia();
    assert_eq!(acia.read(0), status::TDRE);
    for byte in [0xA5, 0x00, 0xFF] {
        for bit in frame(byte) {
            for _ in 0..16 {
                acia.clock_receive(bit);
            }
        }
        assert!(acia.irq());
        assert_eq!(acia.peek(0), status::RDRF | status::TDRE | status::IRQ);
        assert_eq!(acia.read(1), byte);
        assert!(!acia.irq());
    }
    // Two frames unread overrun.
    for bit in [frame(1), frame(2)].concat() {
        for _ in 0..16 {
            acia.clock_receive(bit);
        }
    }
    assert_eq!(acia.read(1), 1);
    assert_ne!(acia.peek(0) & status::OVRN, 0);
}

#[test]
fn the_acia_transmits_frames() {
    let mut acia = acia();
    acia.write(1, 0x5A);
    let mut bits = Vec::new();
    let mut sent = Vec::new();
    for _ in 0..12 {
        for clock in 0..16 {
            sent.extend(acia.clock_transmit());
            if clock == 8 {
                bits.push(acia.txd());
            }
        }
    }
    assert_eq!(sent, [0x5A]);
    let start = bits.iter().position(|bit| !bit).unwrap();
    assert_eq!(bits[start..start + 10], frame(0x5A));
}

#[test]
fn the_tube_carries_bytes_both_ways() {
    let mut tube = Tube::default();
    assert_eq!(tube.host_peek(0), flag::NOT_FULL);
    // One insignificant byte waits in FIFO 3, parasite to host.
    assert_eq!(tube.host_peek(4), flag::AVAILABLE | flag::NOT_FULL);
    // Mirrored every eight bytes.
    tube.host_write(0xFEE9, 0x5A);
    assert_eq!(tube.parasite_read(0xFEF1), 0x5A);
    tube.parasite_write(0xFEFF, 0xA5);
    assert_eq!(tube.host_read(0xFEFF), 0xA5);
    // Register 1 to the host queues 24.
    for n in 0..24 {
        assert_ne!(tube.parasite_peek(0) & flag::NOT_FULL, 0);
        tube.parasite_write(1, n);
    }
    assert_eq!(tube.parasite_peek(0) & flag::NOT_FULL, 0);
    for n in 0..24 {
        assert_eq!(tube.host_read(1), n);
    }
    assert_eq!(tube.host_peek(0) & flag::AVAILABLE, 0);
}

#[test]
fn the_via_counts_timer_1_down() {
    let mut via = VIA6522::default();
    via.write(14, 0xC0);
    via.write(4, 10);
    via.write(5, 0);
    let mut cycles = 0;
    let mut irq = 0;
    while irq == 0 && cycles < 100 {
        via.update_phi2_leading_edge();
        irq = via.update_phi2_trailing_edge();
        cycles += 1;
    }
    assert!((11..=13).contains(&cycles), "{cycles}");
    assert_eq!(via.peek(13), 0xC0);
    // Reading the counter's low byte clears it.
    via.read(4);
    assert_eq!(via.peek(13), 0);
}

#[test]
fn the_adc_converts() {
    let mut adc = UPD7002::default();
    adc.write(0, 0x01);
    assert_ne!(adc.read(0) & 0x80, 0, "converting");
    let mut ticks = 0;
    while adc.read(0) & 0x80 != 0 && ticks < 100_000 {
        adc.update();
        ticks += 1;
    }
    assert!(ticks > 1000, "{ticks}");
    assert_eq!(adc.read(0) & 0x81, 0x01);
}

#[test]
fn the_clock_keeps_its_ram() {
    let mut clock = MC146818::new(&[]);
    clock.set_address(0x20);
    clock.set_data(0x42);
    clock.set_address(0x20);
    assert_eq!(clock.read(), 0x42);
    let saved = clock.ram().to_vec();
    assert_eq!(MC146818::new(&saved).ram(), saved);
    let date = DateParts::default();
    clock.set_time(&date);
}
