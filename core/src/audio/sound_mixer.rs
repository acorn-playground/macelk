//! Turns an 8-bit Acorn's sound, at 250kHz, into samples at the host rate: an SN76489's four channels, or any level.
//!
//! Follows b2's BeebThread audio path (Copyright (C) Tom Seddon, GPLv3): a logarithmic volume table (2dB steps), a
//! 3rd-order RC low-pass filter at 8kHz run at the chip rate, then averaging down to the output rate.

use super::sn76489::Output;

#[rustfmt::skip]
const VOLUMES: [f32; 16] = [
    0.00000, 0.03981, 0.05012, 0.06310, 0.07943, 0.10000, 0.12589, 0.15849,
    0.19953, 0.25119, 0.31623, 0.39811, 0.50119, 0.63096, 0.79433, 1.00000,
];

#[derive(Clone)]
pub struct SoundMixer {
    pub output_rate: i32,
    pub volume: f32,
    alpha: f32,

    // Filter state.
    f0: f32,
    f1: f32,
    f2: f32,
    // Rate conversion: emit a sample each time `error` passes CHIP_RATE.
    error: i32,
    accumulated: f32,
    accumulated_count: i32,
}

impl SoundMixer {
    pub const CHIP_RATE: i32 = 250_000;

    pub fn new(output_rate: i32) -> Self {
        const CUTOFF_HZ: f64 = 8000.0;
        let dt = 1.0 / Self::CHIP_RATE as f64;
        let rc = 1.0 / (2.0 * std::f64::consts::PI * CUTOFF_HZ);
        SoundMixer {
            output_rate,
            volume: 1.0,
            alpha: (dt / (rc + dt)) as f32,
            f0: 0.0,
            f1: 0.0,
            f2: 0.0,
            error: 0,
            accumulated: 0.0,
            accumulated_count: 0,
        }
    }

    /// Feeds one chip tick, with `extra` (the disc drives' noises, at full scale as b2 mixes them) added. Returns a
    /// sample when one is due.
    #[inline]
    pub fn mix(&mut self, output: &Output, extra: f32) -> Option<f32> {
        self.mix_level(Self::level(output) + extra)
    }

    /// An SN76489's four channels, as a level from 0 to 1.
    #[inline]
    pub fn level(output: &Output) -> f32 {
        let v = |i: usize| VOLUMES[(output[i] & 15) as usize];
        (v(0) + v(1) + v(2) + v(3)) * 0.25
    }

    /// Feeds one 250kHz tick at `level` (0 to 1 for a full-scale source).
    #[inline]
    pub fn mix_level(&mut self, level: f32) -> Option<f32> {
        self.f0 += self.alpha * (level - self.f0);
        self.f1 += self.alpha * (self.f0 - self.f1);
        self.f2 += self.alpha * (self.f1 - self.f2);
        self.accumulated += self.f2;
        self.accumulated_count += 1;

        self.error += self.output_rate;
        if self.error < Self::CHIP_RATE {
            return None;
        }
        self.error -= Self::CHIP_RATE;
        let sample = self.accumulated / self.accumulated_count as f32 * self.volume;
        self.accumulated = 0.0;
        self.accumulated_count = 0;
        Some(sample)
    }
}
