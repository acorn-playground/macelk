//! Saving to tape: what the ULA sends in cassette out mode, made into a UEF file. The OS writes a byte at a time at 1200
//! baud with carrier tone between blocks; the bytes arrive here with the time they were written, and a gap longer than a
//! byte or two (or the motor stopping) separates blocks. Each block becomes carrier (chunk &0110, for as long as the gap
//! before it, up to five seconds) and data (&0100, 8N1); the motor being off becomes silence (&0112).

use super::uef::{self, Chunk};

/// 2MHz cycles: a byte at 1200 baud (10 bits) takes 16,667, so a gap of twice that ends a block.
const BLOCK_GAP: u64 = 33_334;
/// The longest carrier written (2400Hz cycles): five seconds.
const MAX_CARRIER: u64 = 2400 * 5;

struct Block {
    /// Carrier before it, in 2400Hz cycles.
    carrier: u16,
    /// Silence before the carrier (the motor was off), in seconds.
    silence: f64,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct TapeRecorder {
    blocks: Vec<Block>,
    last_byte_cycle: Option<u64>,
    motor_on_cycle: u64,
    motor_off_cycle: Option<u64>,
}

impl TapeRecorder {
    /// Bytes recorded so far.
    pub fn byte_count(&self) -> usize {
        self.blocks.iter().map(|b| b.bytes.len()).sum()
    }

    /// The motor switched on or off at `cycle`.
    pub fn motor(&mut self, on: bool, cycle: u64) {
        if on {
            self.motor_on_cycle = cycle;
        } else {
            self.motor_off_cycle = Some(cycle);
            self.last_byte_cycle = None;
        }
    }

    /// A byte written to tape at `cycle`.
    pub fn byte(&mut self, value: u8, cycle: u64) {
        match self.blocks.last_mut() {
            Some(block) if self.last_byte_cycle.is_some_and(|last| cycle.saturating_sub(last) < BLOCK_GAP) => {
                block.bytes.push(value);
            }
            last => {
                // Carrier since the last byte, or since the motor started.
                let since = self.last_byte_cycle.unwrap_or(0).max(self.motor_on_cycle);
                let carrier = (cycle.saturating_sub(since) * 2400 / 2_000_000).clamp(1, MAX_CARRIER) as u16;
                let mut silence = 0.0;
                if last.is_some()
                    && let Some(off) = self.motor_off_cycle.take()
                {
                    silence = (self.motor_on_cycle.saturating_sub(off) as f64 / 2_000_000.0).min(5.0);
                }
                self.blocks.push(Block { carrier, silence, bytes: vec![value] });
            }
        }
        self.last_byte_cycle = Some(cycle);
    }

    /// What's been recorded, as a UEF file.
    pub fn uef(&self) -> Vec<u8> {
        let mut chunks = Vec::new();
        for block in &self.blocks {
            if block.silence > 0.0 {
                // In 1/2400ths of a second (1/(2 × 1200 baud)).
                let units = (block.silence * 2400.0) as u16;
                chunks.push(Chunk { id: 0x0112, data: units.to_le_bytes().to_vec() });
            }
            chunks.push(Chunk { id: 0x0110, data: block.carrier.to_le_bytes().to_vec() });
            chunks.push(Chunk { id: 0x0100, data: block.bytes.clone() });
        }
        // A little carrier to end on, as a recorder runs on.
        chunks.push(Chunk { id: 0x0110, data: vec![0x60, 0x09] });
        uef::file(&chunks)
    }
}
