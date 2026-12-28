//! A cassette: what the tape head plays, as a sequence of segments (carrier tone, framed bytes, gaps), and where the tape
//! is.
//!
//! Time on the tape is counted in slots, each half a cycle of the base frequency's low tone: 1/2400s normally. A slot
//! holds one cycle of high tone (2400Hz), half a cycle of low tone (1200Hz) or silence, so a bit at 1200 baud is two
//! slots (0: one cycle of 1200Hz, 1: two of 2400Hz) and at 300 baud eight. That's the resolution the serial ULA's tone
//! decoder needs.
//!
//! The serial ULA calls `tick` once per 1MHz cycle while the motor is on, and reads `signal`.

use std::sync::Arc;

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::state::Data;
use crate::state::raw_enum::raw_enum;

raw_enum! {
    /// What's under the head.
    pub enum Signal: u8 {
        Silence = 0,
        /// 1200Hz (at the standard base frequency): a 0.
        Low = 1,
        /// 2400Hz: a 1, or carrier.
        High = 2,
    }
}

raw_enum! {
    pub enum Parity: u8 { None = 0, Even = 1, Odd = 2 }
}

/// How bytes are framed: a start bit (0), the data bits from the least significant, an optional parity bit, then stop
/// bits (1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Framing {
    data_bits: usize,
    parity: Parity,
    stop_bits: usize,
}

impl Framing {
    /// The Acorn filing system's 8N1.
    pub const ACORN: Framing = Framing { data_bits: 8, parity: Parity::None, stop_bits: 1 };

    /// None if there aren't 1 to 8 data bits and up to 8 stop bits.
    pub fn new(data_bits: usize, parity: Parity, stop_bits: usize) -> Option<Self> {
        let framing = Framing { data_bits, parity, stop_bits };
        framing.is_valid().then_some(framing)
    }

    fn is_valid(&self) -> bool {
        (1..=8).contains(&self.data_bits) && self.stop_bits <= 8
    }

    fn bits_per_frame(&self) -> usize {
        1 + self.data_bits + (self.parity != Parity::None) as usize + self.stop_bits
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// Constant: carrier (`High`) or a gap (`Silence`).
    Tone(Signal),
    /// Bytes, each framed, each bit `slots_per_bit` slots of one tone.
    Frames { bytes: Vec<u8>, framing: Framing, slots_per_bit: usize },
    /// Slot by slot.
    Pattern(Vec<Signal>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    content: Content,
    /// Length in slots.
    slots: usize,
    /// Slots per second: twice the base frequency, normally 2400.
    rate: u32,
}

impl Segment {
    pub const STANDARD_RATE: u32 = 2400;

    pub fn tone(signal: Signal, slots: usize, rate: u32) -> Self {
        Segment { content: Content::Tone(signal), slots, rate }
    }

    /// Bytes at 1200 baud (`slots_per_bit` 2) or 300 (8).
    pub fn frames(bytes: Vec<u8>, framing: Framing, slots_per_bit: usize, rate: u32) -> Self {
        let slots = bytes.len().saturating_mul(framing.bits_per_frame()).saturating_mul(slots_per_bit);
        Segment { content: Content::Frames { bytes, framing, slots_per_bit }, slots, rate }
    }

    pub fn pattern(signals: Vec<Signal>, rate: u32) -> Self {
        Segment { slots: signals.len(), content: Content::Pattern(signals), rate }
    }

    pub fn content(&self) -> &Content {
        &self.content
    }

    pub fn slots(&self) -> usize {
        self.slots
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    fn seconds(&self) -> f64 {
        self.slots as f64 / self.rate as f64
    }

    fn signal(&self, slot: usize) -> Signal {
        let tone = |high: bool| if high { Signal::High } else { Signal::Low };
        match &self.content {
            Content::Tone(signal) => *signal,
            Content::Pattern(signals) => signals[slot],
            Content::Frames { bytes, framing, slots_per_bit } => {
                let bit = slot / slots_per_bit;
                let frame_bits = framing.bits_per_frame();
                let byte = bytes[bit / frame_bits] as u32 & ((1 << framing.data_bits) - 1);
                let index = bit % frame_bits;
                if index == 0 {
                    Signal::Low
                } else if index <= framing.data_bits {
                    tone(byte >> (index - 1) & 1 != 0)
                } else if index == framing.data_bits + 1 && framing.parity != Parity::None {
                    let odd = byte.count_ones() & 1 != 0;
                    tone(odd != (framing.parity == Parity::Odd))
                } else {
                    Signal::High
                }
            }
        }
    }
}

/// (Position and length as numbers a save state might have anything in: see `Tape::restore`.)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TapeState {
    segments: Arc<Vec<Segment>>,
    segment_index: i64,
    slot: i64,
    phase: i64,
}

#[derive(Clone)]
pub struct Tape {
    segments: Arc<Vec<Segment>>,

    // Position.
    segment_index: usize,
    slot: usize,
    /// Toward the next slot: `rate` per microsecond, a slot every million.
    phase: u32,
    /// The current segment's rate; 0 at the end of the tape.
    rate: u32,
    signal: Signal,
}

impl Tape {
    pub fn new(segments: Vec<Segment>) -> Self {
        Self::from_state(&TapeState { segments: Arc::new(segments), segment_index: 0, slot: 0, phase: 0 })
    }

    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    #[inline]
    pub fn signal(&self) -> Signal {
        self.signal
    }

    pub fn is_at_end(&self) -> bool {
        self.segment_index == self.segments.len()
    }

    pub fn rewind(&mut self) {
        self.segment_index = 0;
        self.slot = 0;
        self.phase = 0;
        self.enter_segment();
    }

    /// Seconds from the start of the tape to its end.
    pub fn duration(&self) -> f64 {
        self.segments.iter().map(Segment::seconds).sum()
    }

    /// Seconds from the start of the tape to the head.
    pub fn elapsed(&self) -> f64 {
        let before: f64 = self.segments[..self.segment_index].iter().map(Segment::seconds).sum();
        match self.segments.get(self.segment_index) {
            Some(s) => before + (self.slot as f64 + self.phase as f64 / 1_000_000.0) / s.rate as f64,
            None => before,
        }
    }

    /// Moves the tape on a microsecond; true when `signal` has changed.
    #[inline]
    pub fn tick(&mut self) -> bool {
        let old = self.signal;
        self.advance() && self.signal != old
    }

    /// Moves the tape on a microsecond; true when a new slot started (even one with the same signal), for the Electron
    /// ULA, which counts the tone's cycles rather than looking at the tone.
    #[inline]
    pub fn advance(&mut self) -> bool {
        self.phase += self.rate;
        if self.phase < 1_000_000 {
            return false;
        }
        self.phase -= 1_000_000;
        self.next_slot();
        true
    }

    fn next_slot(&mut self) {
        self.slot += 1;
        let segment = &self.segments[self.segment_index];
        if self.slot == segment.slots {
            self.slot = 0;
            self.segment_index += 1;
            self.enter_segment();
        } else {
            self.signal = segment.signal(self.slot);
        }
    }

    fn enter_segment(&mut self) {
        (self.rate, self.signal) = match self.segments.get(self.segment_index) {
            Some(segment) => (segment.rate, segment.signal(self.slot)),
            None => (0, Signal::Silence),
        };
    }

    // State

    /// The tape's contents and position.
    pub fn state(&self) -> TapeState {
        TapeState {
            segments: self.segments.clone(),
            segment_index: self.segment_index as i64,
            slot: self.slot as i64,
            phase: self.phase as i64,
        }
    }

    pub fn from_state(state: &TapeState) -> Self {
        let mut tape =
            Tape { segments: Arc::default(), segment_index: 0, slot: 0, phase: 0, rate: 0, signal: Signal::Silence };
        tape.restore(state);
        tape
    }

    pub fn restore(&mut self, state: &TapeState) {
        self.segments = state.segments.clone();
        if self.segments.iter().any(|s| s.slots == 0) {
            Arc::make_mut(&mut self.segments).retain(|s| s.slots > 0);
        }
        self.segment_index = state.segment_index.clamp(0, self.segments.len() as i64) as usize;
        self.slot =
            self.segments.get(self.segment_index).map_or(0, |s| state.slot.clamp(0, s.slots as i64 - 1) as usize);
        self.phase = state.phase.clamp(0, 999_999) as u32;
        self.enter_segment();
    }
}

/// How a segment's saved. Bytes and patterns are data, not arrays of numbers.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedSegment {
    rate: i64,
    tone: Option<Signal>,
    slots: Option<i64>,
    bytes: Option<Data>,
    framing: Option<Framing>,
    slots_per_bit: Option<i64>,
    pattern: Option<Data>,
}

impl Serialize for Segment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut saved = SavedSegment {
            rate: self.rate as i64,
            tone: None,
            slots: None,
            bytes: None,
            framing: None,
            slots_per_bit: None,
            pattern: None,
        };
        match &self.content {
            Content::Tone(signal) => {
                saved.tone = Some(*signal);
                saved.slots = Some(self.slots as i64);
            }
            Content::Frames { bytes, framing, slots_per_bit } => {
                saved.bytes = Some(Data(bytes.clone()));
                saved.framing = Some(*framing);
                saved.slots_per_bit = Some(*slots_per_bit as i64);
            }
            Content::Pattern(signals) => saved.pattern = Some(Data(signals.iter().map(|s| *s as u8).collect())),
        }
        saved.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Segment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = SavedSegment::deserialize(deserializer)?;
        // (Above a million, a slot would take less than a microsecond.)
        let rate = u32::try_from(saved.rate)
            .ok()
            .filter(|r| (1..=1_000_000).contains(r))
            .ok_or(D::Error::custom("bad tape rate"))?;
        if let Some(signal) = saved.tone {
            let slots = saved.slots.ok_or(D::Error::missing_field("slots"))?;
            Ok(Segment::tone(signal, slots.max(0) as usize, rate))
        } else if let Some(bytes) = saved.bytes {
            let framing = saved.framing.ok_or(D::Error::missing_field("framing"))?;
            let slots_per_bit = saved.slots_per_bit.ok_or(D::Error::missing_field("slotsPerBit"))?;
            if !framing.is_valid() || slots_per_bit <= 0 {
                return Err(D::Error::custom("bad framing"));
            }
            Ok(Segment::frames(bytes.0, framing, slots_per_bit as usize, rate))
        } else {
            let raw = saved.pattern.ok_or(D::Error::missing_field("pattern"))?;
            let signals = raw.iter().map(|&byte| Signal::from_raw(byte).ok_or(D::Error::custom("bad signal")));
            Ok(Segment::pattern(signals.collect::<Result<_, _>>()?, rate))
        }
    }
}
