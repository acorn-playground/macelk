//! SN76489 sound generator, clocked at 250kHz.
//!
//! A port of b2's SN76489.cpp (Copyright (C) Tom Seddon, GPLv3).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// Period, as set by the %1xx0xxxx and %0xxxxxxx commands.
    pub frequency: u16,
    /// 15 = loudest.
    pub volume: u8,
    /// Counts down to 0, then the output toggles.
    pub counter: u16,
    pub mask: u8,
}

/// The four channels' current output levels, 0-15.
pub type Output = [u8; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SN76489 {
    pub(crate) channels: [Channel; 4],
    pub(crate) register: u8,
    noise_seed: u16,
    noise_toggle: bool,
}

impl SN76489 {
    /// `tone`: the power-on beep (all channels at full volume until the OS silences them).
    pub fn new(tone: bool) -> Self {
        SN76489 {
            channels: [Channel { frequency: 1023, volume: if tone { 15 } else { 0 }, counter: 0, mask: 0xFF }; 4],
            register: 0,
            noise_seed: 1 << 14,
            noise_toggle: true,
        }
    }

    /// Advances one 250kHz tick. `write` is the write strobe (IC32 bit 0 low), with `value` on the data bus.
    #[inline]
    pub fn update(&mut self, write: bool, value: u8) -> Output {
        let mut output = [0; 4];

        // Tone channels.
        for (channel, output) in self.channels[..3].iter_mut().zip(&mut output) {
            *output = channel.volume & channel.mask;
            channel.counter = channel.counter.saturating_sub(1);
            if channel.counter == 0 {
                channel.mask = !channel.mask;
                channel.counter = if channel.frequency == 0 { 1024 } else { channel.frequency };
            }
        }

        // Noise channel.
        let mut noise = self.channels[3];
        noise.counter = noise.counter.saturating_sub(1);
        if noise.counter == 0 {
            self.noise_toggle = !self.noise_toggle;
            if self.noise_toggle {
                let bit =
                    if noise.frequency & 4 != 0 { self.next_white_noise_bit() } else { self.next_periodic_noise_bit() };
                noise.mask = if bit { 0xFF } else { 0x00 };
            }
            noise.counter = match noise.frequency & 3 {
                // Clocked by tone channel 2.
                3 if self.channels[2].frequency == 0 => 1024,
                3 => self.channels[2].frequency,
                2 => 0x40,
                1 => 0x20,
                _ => 0x10,
            };
        }
        output[3] = noise.volume & noise.mask;
        self.channels[3] = noise;

        if write {
            self.write(value);
        }
        output
    }

    fn write(&mut self, value: u8) {
        if value & 0x80 != 0 {
            // Latch/data byte.
            self.register = value >> 4 & 7;
            let v = value & 0x0F;
            let channel = &mut self.channels[(self.register >> 1) as usize];
            if self.register & 1 != 0 {
                channel.volume = v ^ 0x0F;
            } else {
                channel.frequency = (channel.frequency & !0x0F) | v as u16;
                if self.register == 6 {
                    self.noise_seed = 1 << 14;
                }
            }
        } else {
            // Data byte.
            let v = value & 0x3F;
            let channel = &mut self.channels[(self.register >> 1) as usize];
            if self.register & 1 != 0 {
                channel.volume = (v & 0x0F) ^ 0x0F;
            } else if self.register == 6 {
                channel.frequency = v as u16;
                self.noise_seed = 1 << 14;
            } else {
                channel.frequency = (channel.frequency & 0x0F) | (v as u16) << 4;
            }
        }
    }

    // http://www.zeridajh.org/articles/various/sn76489/index.htm
    fn next_white_noise_bit(&mut self) -> bool {
        let feed = (self.noise_seed >> 1 ^ self.noise_seed) & 1;
        self.noise_seed = (self.noise_seed & 0x7FFF) >> 1 | feed << 14;
        self.noise_seed & 1 != 0
    }

    fn next_periodic_noise_bit(&mut self) -> bool {
        let result = self.noise_seed & 1 != 0;
        self.noise_seed = (self.noise_seed >> 1 | self.noise_seed << 14) & 0x7FFF;
        result
    }
}
