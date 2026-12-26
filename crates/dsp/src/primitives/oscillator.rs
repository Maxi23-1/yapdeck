/// Band-limited sawtooth and square (PolyBLEP).
#[derive(Clone, Copy, Default)]
pub(crate) struct Oscillator {
    pub phase: f32,
    step: f32,
}

impl Oscillator {
    pub fn at(phase: f32) -> Self {
        Self { phase, step: 0.0 }
    }

    pub fn set(&mut self, sample_rate: f32, hz: f32) {
        self.step = (hz / sample_rate).min(0.45);
    }

    #[inline]
    fn advance(&mut self) -> f32 {
        self.phase += self.step;
        self.phase -= self.phase.floor();
        self.phase
    }

    #[inline]
    pub fn saw(&mut self) -> f32 {
        let phase = self.advance();
        2.0 * phase - 1.0 - self.correction(phase)
    }

    #[inline]
    pub fn square(&mut self) -> f32 {
        let phase = self.advance();
        let opposite = (phase + 0.5).fract();
        let naive = if phase < 0.5 { 1.0 } else { -1.0 };
        naive + self.correction(phase) - self.correction(opposite)
    }

    /// Smooths the jump of a waveform that steps at phase zero.
    #[inline]
    fn correction(&self, phase: f32) -> f32 {
        if phase < self.step {
            let t = phase / self.step;
            2.0 * t - t * t - 1.0
        } else if phase > 1.0 - self.step {
            let t = (phase - 1.0) / self.step;
            t * t + 2.0 * t + 1.0
        } else {
            0.0
        }
    }
}
