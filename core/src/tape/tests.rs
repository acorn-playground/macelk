use super::csw::CSWError;
use super::inflate::{crc32, gunzip, inflate};
use super::tape::{Content, Framing, Segment, Signal, TapeState};
use super::uef::{self, Chunk, UEFError};
use super::{Tape, TapeRecorder};
use crate::test_support::resource;

/// Plays a tape through, collecting each slot's signal.
fn slots(tape: &mut Tape) -> Vec<Signal> {
    let mut slots = Vec::new();
    while !tape.is_at_end() {
        let signal = tape.signal();
        if tape.advance() {
            slots.push(signal);
        }
    }
    slots
}

#[test]
fn bytes_play_as_framed_tones() {
    let mut tape = Tape::new(vec![
        Segment::tone(Signal::High, 4, 2400),
        Segment::frames(vec![0xA5], Framing::ACORN, 2, 2400),
        Segment::tone(Signal::Silence, 3, 2400),
    ]);
    assert!((tape.duration() - 27.0 / 2400.0).abs() < 1e-9);
    // Start, 10100101 from the least significant, stop.
    let bits = [false, true, false, true, false, false, true, false, true, true];
    let mut expected = vec![Signal::High; 4];
    expected.extend(bits.iter().flat_map(|&bit| [if bit { Signal::High } else { Signal::Low }; 2]));
    expected.extend([Signal::Silence; 3]);
    assert_eq!(slots(&mut tape), expected);
    assert!((tape.elapsed() - tape.duration()).abs() < 1e-9);
    tape.rewind();
    assert_eq!((tape.elapsed(), tape.is_at_end()), (0.0, false));
}

#[test]
fn a_real_tape_reads() {
    let file = resource("tapes/pugwash.uef");
    let mut tape = uef::tape(&file).unwrap();
    assert!((tape.duration() - 27.606).abs() < 0.001);
    let bytes: usize = tape
        .segments()
        .iter()
        .map(|segment| if let Content::Frames { bytes, .. } = segment.content() { bytes.len() } else { 0 })
        .sum();
    assert!(bytes > 1000, "{bytes}");

    // Halfway through, it goes on from its state as it would have.
    for _ in 0..15_000_000 {
        tape.tick();
    }
    let mut plist = Vec::new();
    plist::to_writer_binary(&mut plist, &tape.state()).unwrap();
    let state: TapeState = plist::from_bytes(&plist).unwrap();
    let mut other = Tape::from_state(&state);
    assert_eq!(other.elapsed(), tape.elapsed());
    for _ in 0..1_000_000 {
        assert_eq!((other.tick(), other.signal()), (tape.tick(), tape.signal()));
    }
}

#[test]
fn bad_images_are_refused() {
    assert_eq!(uef::tape(b"nonsense").err(), Some(UEFError::NotUEF));
    let mut file = uef::file(&[Chunk { id: 0x0100, data: vec![1, 2, 3] }]);
    file.pop();
    assert_eq!(uef::tape(&file).err(), Some(UEFError::Truncated(0x0100)));
    assert_eq!(super::csw::tape(b"nonsense").err(), Some(CSWError::NotCSW));
    assert!(gunzip(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0, 0xFF]).is_none());
}

#[test]
fn a_recording_reads_back() {
    let mut recorder = TapeRecorder::default();
    recorder.motor(true, 0);
    // Five seconds of carrier, a block, half a second of carrier, and another.
    let mut cycle = 10_000_000;
    let blocks = [b"*FIRST".to_vec(), b"*SECOND".to_vec()];
    for block in &blocks {
        for &byte in block {
            recorder.byte(byte, cycle);
            cycle += 16_667;
        }
        cycle += 1_000_000;
    }
    assert_eq!(recorder.byte_count(), 13);
    let tape = uef::tape(&recorder.uef()).unwrap();
    let read: Vec<_> = tape
        .segments()
        .iter()
        .filter_map(|segment| if let Content::Frames { bytes, .. } = segment.content() { Some(bytes) } else { None })
        .cloned()
        .collect();
    assert_eq!(read, blocks);
}

#[test]
fn csw_pulses_become_tones() {
    // At 48kHz a high tone's half cycles are 10 samples, a low's 20; then a gap.
    let mut file = b"Compressed Square Wave\x1A".to_vec();
    file.extend([1, 1, 0x80, 0xBB, 1, 0, 0, 0, 0]);
    assert_eq!(file.len(), 0x20);
    file.extend([10, 10, 10, 10, 20, 20, 0, 0x80, 0xBB, 0, 0]);
    let mut tape = Tape::from_image(&file).unwrap();
    let played = slots(&mut tape);
    assert_eq!(played[..4], [Signal::High, Signal::High, Signal::Low, Signal::Low]);
    assert!((tape.duration() - 1.0).abs() < 0.01 && played[4..].iter().all(|&s| s == Signal::Silence));
}

#[test]
fn inflates() {
    // "hello hello hello hello\n", as zlib deflates it.
    let stored = [1, 5, 0, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
    assert_eq!(inflate(&stored), Some((b"hello".to_vec(), stored.len())));
    let fixed = [0xCB, 0x48, 0xCD, 0xC9, 0xC9, 0x57, 0xC8, 0x40, 0x27, 0xB9, 0x00];
    assert_eq!(inflate(&fixed).map(|(bytes, _)| bytes), Some(b"hello hello hello hello\n".to_vec()));
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}
