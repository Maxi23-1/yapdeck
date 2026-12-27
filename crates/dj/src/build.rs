//! Noise that rises towards a big moment.

use crate::{Frame, RATE};

pub struct Noise {
    seed: u32,
    level: f32,
    /// How far the rise has come, 0 to 1.
    pub at: f32,
    band: [Frame; 2],
}

impl Noise {
    pub fn new() -> Self {
        Self {
            seed: 0x9e37_79b9,
            level: 0.0,
            at: 0.0,
            band: [[0.0; 2]; 2],
        }
    }

    pub fn is_silent(&self) -> bool {
        self.level < 1e-4 && self.at == 0.0
    }

    pub fn render(&mut self, out: &mut [Frame]) {
        if self.is_silent() {
            return;
        }
        let wanted = self.at * self.at * 0.24;
        let hertz = 300.0 * (9000.0f32 / 300.0).powf(self.at);
        let g = (std::f32::consts::PI * hertz / RATE).tan();
        const K: f32 = 0.75;
        let a = 1.0 / (1.0 + g * (g + K));
        for frame in out {
            self.level += (wanted - self.level) * 0.002;
            for (side, sample) in frame.iter_mut().enumerate() {
                self.seed ^= self.seed << 13;
                self.seed ^= self.seed >> 17;
                self.seed ^= self.seed << 5;
                let white = self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                let [z1, z2] = [self.band[0][side], self.band[1][side]];
                let high = (white - (g + K) * z1 - z2) * a;
                let band = g * high + z1;
                let low = g * band + z2;
                self.band[0][side] = g * high + band;
                self.band[1][side] = g * band + low;
                *sample += (band + high * 0.25) * self.level;
            }
        }
    }
}
