//! UEF tape images (https://mdfs.net/Docs/Comp/BBC/FileFormat/UEFSpecs.htm), plain or gzipped, read into a `Tape`.
//!
//! Chunks played: &0100 (8N1 data), &0102 (explicit bits), &0104 (defined format data), &0110 (carrier), &0111 (carrier
//! with a dummy &AA byte), &0112 and &0116 (gaps), &0113 (base frequency), &0114 (security cycles, approximately: each is
//! a whole cycle, high or low, ignoring the half cycles at either end), &0117 (300/1200 baud). Everything else (origin,
//! instructions, inlay, phase changes, markers, ...) is skipped.

use super::inflate::{gunzip, is_gzip};
use super::tape::{Framing, Parity, Segment, Signal, Tape};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UEFError {
    NotUEF,
    BadGzip,
    /// A chunk (its ID) runs off the end of the file.
    Truncated(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub id: u16,
    pub data: Vec<u8>,
}

const IDENTIFIER: &[u8] = b"UEF File!\0";

/// The chunks of a UEF file, gunzipping it first if need be.
pub fn chunks(file: &[u8]) -> Result<Vec<Chunk>, UEFError> {
    if is_gzip(file) { read_chunks(&gunzip(file).ok_or(UEFError::BadGzip)?) } else { read_chunks(file) }
}

fn read_chunks(bytes: &[u8]) -> Result<Vec<Chunk>, UEFError> {
    if bytes.len() < 12 || !bytes.starts_with(IDENTIFIER) {
        return Err(UEFError::NotUEF);
    }
    let mut rest = &bytes[12..];
    let mut chunks = Vec::new();
    while let Some((&[id0, id1, s0, s1, s2, s3], after)) = rest.split_first_chunk() {
        let id = u16::from_le_bytes([id0, id1]);
        let size = u32::from_le_bytes([s0, s1, s2, s3]) as usize;
        let (data, after) = after.split_at_checked(size).ok_or(UEFError::Truncated(id))?;
        chunks.push(Chunk { id, data: data.to_vec() });
        rest = after;
    }
    Ok(chunks)
}

/// An uncompressed UEF file of `chunks` (version 0.10).
pub fn file(chunks: &[Chunk]) -> Vec<u8> {
    let mut bytes = [IDENTIFIER, &[10, 0]].concat();
    for chunk in chunks {
        bytes.extend(chunk.id.to_le_bytes());
        bytes.extend((chunk.data.len() as u32).to_le_bytes());
        bytes.extend(&chunk.data);
    }
    bytes
}

/// The tape a UEF file plays.
pub fn tape(file: &[u8]) -> Result<Tape, UEFError> {
    Ok(Tape::new(segments(&chunks(file)?)))
}

fn segments(chunks: &[Chunk]) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut rate = Segment::STANDARD_RATE;
    let mut slots_per_bit = 2;

    for chunk in chunks {
        let d = &chunk.data;
        let u16_at = |i: usize| d.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
        let f32_at_start = || d.first_chunk().map(|b| f32::from_le_bytes(*b) as f64).filter(|v| v.is_finite());
        let acorn = |bytes: Vec<u8>| Segment::frames(bytes, Framing::ACORN, slots_per_bit, rate);

        match chunk.id {
            0x0100 => segments.push(acorn(d.clone())),
            0x0102 => {
                // The first byte: how many of the chunk's bits (counting itself) aren't played. Bits go least
                // significant first.
                let Some(&unused) = d.first() else { continue };
                let count = (d.len() * 8).saturating_sub(unused as usize).min((d.len() - 1) * 8);
                let signals = (0..count).flat_map(|i| {
                    let signal = if d[1 + i / 8] >> (i % 8) & 1 != 0 { Signal::High } else { Signal::Low };
                    std::iter::repeat_n(signal, slots_per_bit)
                });
                segments.push(Segment::pattern(signals.collect(), rate));
            }
            0x0104 => {
                let &[data_bits, parity, stop_bits, ref bytes @ ..] = d.as_slice() else { continue };
                let parity = match parity {
                    b'E' => Parity::Even,
                    b'O' => Parity::Odd,
                    _ => Parity::None,
                };
                // Negative stop bits (an extra short wave, for the Atom) play as positive.
                let stop_bits = (stop_bits as i8).unsigned_abs().min(8);
                let Some(framing) = Framing::new(data_bits as usize, parity, stop_bits as usize) else { continue };
                segments.push(Segment::frames(bytes.to_vec(), framing, slots_per_bit, rate));
            }
            0x0110 => segments.push(Segment::tone(Signal::High, u16_at(0), rate)),
            0x0111 => {
                segments.push(Segment::tone(Signal::High, u16_at(0), rate));
                segments.push(acorn(vec![0xAA]));
                segments.push(Segment::tone(Signal::High, u16_at(2), rate));
            }
            0x0112 => segments.push(Segment::tone(Signal::Silence, u16_at(0), rate)),
            0x0113 => {
                if let Some(frequency) = f32_at_start().filter(|f| (300.0..=10_000.0).contains(f)) {
                    rate = (2.0 * frequency).round() as u32;
                }
            }
            0x0114 => {
                // 24-bit cycle count, then the first and last cycles' shapes, then a bit a cycle, most significant
                // first: 1 a high tone cycle (a slot), 0 a low one (two).
                let &[c0, c1, c2, _, _, ref bits @ ..] = d.as_slice() else { continue };
                let count = (u32::from_le_bytes([c0, c1, c2, 0]) as usize).min(bits.len() * 8);
                let mut signals = Vec::with_capacity(count);
                for i in 0..count {
                    if bits[i / 8] << (i % 8) & 0x80 != 0 {
                        signals.push(Signal::High);
                    } else {
                        signals.extend([Signal::Low, Signal::Low]);
                    }
                }
                segments.push(Segment::pattern(signals, rate));
            }
            0x0116 => {
                if let Some(seconds) = f32_at_start().filter(|s| *s > 0.0 && *s < 3600.0) {
                    segments.push(Segment::tone(Signal::Silence, (seconds * rate as f64).round() as usize, rate));
                }
            }
            0x0117 => {
                let baud = u16_at(0);
                if baud > 0 && baud <= 2400 {
                    slots_per_bit = 2400 / baud;
                }
            }
            _ => {}
        }
    }
    segments
}
