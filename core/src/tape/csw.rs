//! CSW tape images (Compressed Square Wave, versions 1 and 2, RLE or Z-RLE): recordings of the tape's square wave as
//! pulse (half wave) lengths.
//!
//! Pulses are read back into slots by length: two short ones (about 1/4800s each) are a cycle of high tone, a long one
//! (1/2400s) half a cycle of low tone, and anything much longer silence.

use super::inflate::decompress_zlib;
use super::tape::{Segment, Signal, Tape};
use super::uef::{self, UEFError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CSWError {
    NotCSW,
    Unsupported,
    BadData,
}

const SIGNATURE: &[u8] = b"Compressed Square Wave\x1A";

pub fn tape(file: &[u8]) -> Result<Tape, CSWError> {
    let (rate, pulses) = pulses(file)?;
    Ok(Tape::new(segments(&pulses, rate)))
}

/// The sample rate and the pulse lengths (in samples).
pub fn pulses(file: &[u8]) -> Result<(u32, Vec<u32>), CSWError> {
    if file.len() < 0x20 || !file.starts_with(SIGNATURE) {
        return Err(CSWError::NotCSW);
    }
    let (rate, compression, data_start) = match file[0x17] {
        1 => (u16::from_le_bytes([file[0x19], file[0x1A]]) as u32, file[0x1B], 0x20),
        2 if file.len() < 0x34 => return Err(CSWError::NotCSW),
        2 => (
            u32::from_le_bytes([file[0x19], file[0x1A], file[0x1B], file[0x1C]]),
            file[0x21],
            0x34 + file[0x23] as usize,
        ),
        _ => return Err(CSWError::Unsupported),
    };
    let data = file.get(data_start..).filter(|_| rate > 0).ok_or(CSWError::BadData)?;
    let inflated;
    let mut data = match compression {
        1 => data,
        2 => {
            inflated = decompress_zlib(data).ok_or(CSWError::BadData)?;
            &inflated
        }
        _ => return Err(CSWError::Unsupported),
    };
    let mut pulses = Vec::new();
    while let Some((&byte, rest)) = data.split_first() {
        if byte != 0 {
            pulses.push(byte as u32);
            data = rest;
        } else {
            let (length, rest) = rest.split_first_chunk().ok_or(CSWError::BadData)?;
            pulses.push(u32::from_le_bytes(*length));
            data = rest;
        }
    }
    Ok((rate, pulses))
}

fn segments(pulses: &[u32], sample_rate: u32) -> Vec<Segment> {
    let slot_rate = Segment::STANDARD_RATE;
    let mut signals = Vec::new();
    let mut segments = Vec::new();
    let mut pending_short = false;
    for &pulse in pulses {
        // In slots (1/2400s): a high tone half wave is 0.5, a low 1.
        let slots = pulse as f64 * slot_rate as f64 / sample_rate as f64;
        if slots < 0.75 {
            if pending_short {
                signals.push(Signal::High);
            }
            pending_short = !pending_short;
        } else if slots < 4.0 {
            pending_short = false;
            signals.push(Signal::Low);
        } else {
            pending_short = false;
            if !signals.is_empty() {
                segments.push(Segment::pattern(std::mem::take(&mut signals), slot_rate));
            }
            segments.push(Segment::tone(Signal::Silence, slots.round() as usize, slot_rate));
        }
    }
    if !signals.is_empty() {
        segments.push(Segment::pattern(signals, slot_rate));
    }
    segments
}

/// Why a tape image can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeImageError {
    CSW(CSWError),
    UEF(UEFError),
}

impl Tape {
    /// A tape from a UEF (plain or gzipped) or CSW image.
    pub fn from_image(image: &[u8]) -> Result<Tape, TapeImageError> {
        if image.starts_with(SIGNATURE) {
            tape(image).map_err(TapeImageError::CSW)
        } else {
            uef::tape(image).map_err(TapeImageError::UEF)
        }
    }
}
