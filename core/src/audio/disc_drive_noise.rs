//! The disc drives' mechanical noises: the motor spinning up, running and down, the head stepping and seeking.
//!
//! As b2 does it (BBCMicro.cpp's StepSound and UpdateDiscDriveSound, Copyright (C) Tom Seddon, GPLv3), with MAME's
//! recorded samples (CC0), and mixed in at the sound chip's 250kHz. b2 sees each step; the drives here announce a seek
//! with its steps and step rate (as jsbeeb's ddnoise has them), so a seek of more than one step plays MAME's seek sample
//! for that rate (b2's choice of it) for as long as the seek lasts.

use crate::discs::disc_drive::DriveEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    SpinStartLoaded,
    SpinStartEmpty,
    SpinLoaded,
    SpinEmpty,
    SpinEnd,
    Step,
    Seek2ms,
    Seek6ms,
    Seek12ms,
    Seek20ms,
}

/// One drive type's samples, mono, at their own rate.
pub struct DiscDriveSounds {
    rate: f64,
    samples: [Vec<f32>; DiscDriveSounds::COUNT],
}

impl DiscDriveSounds {
    /// How many sounds there are.
    pub const COUNT: usize = 10;

    /// `samples` has one array for each of `Sound`'s cases, in order. (None if any's empty.)
    pub fn new(rate: f64, samples: [Vec<f32>; Self::COUNT]) -> Option<Self> {
        samples.iter().all(|s| !s.is_empty()).then_some(DiscDriveSounds { rate, samples })
    }

    /// The samples' rate.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    fn sound(&self, sound: Sound) -> &[f32] {
        &self.samples[sound as usize]
    }

    /// A 16-bit PCM WAV file's first channel and rate.
    pub fn decode_wav(bytes: &[u8]) -> Option<(f64, Vec<f32>)> {
        let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        let u32_at = |i: usize| u16_at(i) as usize | (u16_at(i + 2) as usize) << 16;
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return None;
        }
        let (mut rate, mut channels, mut bits) = (0, 0, 0);
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let size = u32_at(at + 4);
            let body = at + 8;
            if body + size > bytes.len() {
                return None;
            }
            match &bytes[at..at + 4] {
                b"fmt " if size >= 16 => {
                    if u16_at(body) != 1 {
                        return None; // PCM
                    }
                    channels = u16_at(body + 2) as usize;
                    rate = u32_at(body + 4);
                    bits = u16_at(body + 14);
                }
                b"data" => {
                    if bits != 16 || channels == 0 || rate == 0 {
                        return None;
                    }
                    let samples = bytes[body..body + size]
                        .chunks_exact(2 * channels)
                        .map(|frame| i16::from_le_bytes([frame[0], frame[1]]) as f32 / 32768.0)
                        .collect();
                    return Some((rate as f64, samples));
                }
                _ => {}
            }
            at = body + size + (size & 1);
        }
        None
    }
}

/// A sample playing from `position` (in the sample's frames), until `end`.
#[derive(Clone, Copy)]
struct Voice {
    sound: Sound,
    position: f64,
    end: f64,
}

impl Voice {
    fn new(sound: Sound) -> Self {
        Voice { sound, position: 0.0, end: f64::INFINITY }
    }
}

/// One drive's noises.
#[derive(Clone, Default)]
pub struct DiscDriveNoise {
    spin: Option<Voice>,
    /// A step or a seek.
    head: Option<Voice>,
}

impl DiscDriveNoise {
    pub fn event(&mut self, event: DriveEvent, has_disc: bool, sounds: &DiscDriveSounds) {
        match event {
            DriveEvent::StartSpinning => {
                self.spin = Some(Voice::new(if has_disc { Sound::SpinStartLoaded } else { Sound::SpinStartEmpty }));
            }
            DriveEvent::StopSpinning => self.spin = Some(Voice::new(Sound::SpinEnd)),
            DriveEvent::SeekStart { steps, step_ms } => match steps.abs() {
                0 => {}
                1 => self.head = Some(Voice::new(Sound::Step)),
                steps => {
                    // b2's choice of sample for the step rate.
                    let sound = match step_ms {
                        17.. => Sound::Seek20ms,
                        10.. => Sound::Seek12ms,
                        4.. => Sound::Seek6ms,
                        _ => Sound::Seek2ms,
                    };
                    let length = sounds.sound(sound).len() as f64;
                    let end = length.min((steps * step_ms) as f64 / 1000.0 * sounds.rate);
                    self.head = Some(Voice { sound, position: 0.0, end });
                }
            },
            DriveEvent::SeekEnd { .. } => {
                // The head's stopped, perhaps short of where it was going.
                if let Some(seek) = &mut self.head
                    && seek.sound != Sound::Step
                {
                    seek.end = seek.end.min(seek.position);
                }
            }
        }
    }

    /// The next sample at the chip rate: `step` frames of the samples' own rate a tick.
    #[inline]
    pub fn next(&mut self, sounds: &DiscDriveSounds, step: f64) -> f32 {
        let mut level = 0.0;
        if let Some(voice) = &mut self.spin {
            let samples = sounds.sound(voice.sound);
            level += samples[(voice.position as usize).min(samples.len() - 1)];
            voice.position += step;
            if voice.position >= samples.len() as f64 {
                let position = voice.position - samples.len() as f64;
                let looped = |sound| Some(Voice { position, ..Voice::new(sound) });
                self.spin = match voice.sound {
                    Sound::SpinStartLoaded | Sound::SpinLoaded => looped(Sound::SpinLoaded),
                    Sound::SpinStartEmpty | Sound::SpinEmpty => looped(Sound::SpinEmpty),
                    _ => None,
                };
            }
        }
        if let Some(voice) = &mut self.head {
            let samples = sounds.sound(voice.sound);
            level += samples[(voice.position as usize).min(samples.len() - 1)];
            voice.position += step;
            if voice.position >= voice.end.min(samples.len() as f64) {
                self.head = None;
            }
        }
        level
    }
}
