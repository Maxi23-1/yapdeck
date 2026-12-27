//! Keeps loud audio below full scale by turning it down for a moment instead of cutting its peaks
//! off, so that sounds can be turned up far beyond their normal level.

/// Peaks are held here. The rest up to 1.0 is where [`crate::soft_clip`] rounds off.
const CEILING: f32 = 0.8;
const RELEASE_SECONDS: f32 = 0.09;
/// Half a wave of the deepest bass. Letting go between the two peaks of one wave would distort it.
const HOLD_SECONDS: f32 = 0.012;

pub struct Limiter {
    envelope: f32,
    fall: f32,
    hold: u32,
    held: u32,
}

impl Limiter {
    pub fn new(rate: u32) -> Self {
        Self {
            envelope: 0.0,
            fall: (-1.0 / (RELEASE_SECONDS * rate as f32)).exp(),
            hold: (HOLD_SECONDS * rate as f32) as u32,
            held: 0,
        }
    }

    fn gain(&mut self, peak: f32) -> f32 {
        // Peaks of a steady tone differ by a hair, and each of them counts.
        if peak >= self.envelope * 0.999 {
            self.envelope = peak.max(self.envelope);
            self.held = self.hold;
        } else if self.held > 0 {
            self.held -= 1;
        } else {
            self.envelope *= self.fall;
        }
        if self.envelope > CEILING {
            CEILING / self.envelope
        } else {
            1.0
        }
    }

    pub fn mono(&mut self, sample: f32) -> f32 {
        sample * self.gain(sample.abs())
    }

    /// Both channels are turned down together, so the sound stays where it is.
    pub fn stereo(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let gain = self.gain(frame[0].abs().max(frame[1].abs()));
            frame[0] *= gain;
            frame[1] *= gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One second at 48 kHz.
    fn tone(hertz: f32, level: f32) -> impl Iterator<Item = f32> {
        (0..48_000).map(move |n| {
            let turns = (n as f32 / 48_000.0 * hertz).fract();
            (turns * std::f32::consts::TAU).sin() * level
        })
    }

    #[test]
    fn leaves_normal_levels_alone() {
        let mut limiter = Limiter::new(48_000);
        assert!(tone(440.0, 0.79).all(|sample| limiter.mono(sample) == sample));
    }

    #[test]
    fn five_times_as_loud_still_sounds_like_the_original() {
        for hertz in [50.0, 440.0, 3000.0] {
            let mut limiter = Limiter::new(48_000);
            let out: Vec<f32> = tone(hertz, 5.0).map(|s| limiter.mono(s)).collect();
            assert!(out.iter().all(|sample| sample.abs() <= CEILING + 1e-4));
            // Once settled it is the same tone, only quieter.
            let wanted = || tone(hertz, CEILING).skip(24_000);
            let error: f32 = out[24_000..]
                .iter()
                .zip(wanted())
                .map(|(a, b)| (a - b).powi(2))
                .sum();
            let level: f32 = wanted().map(|b| b * b).sum();
            let part = (error / level).sqrt();
            assert!(part < 0.005, "{part} at {hertz} Hz");
        }
    }

    #[test]
    fn recovers_after_a_peak() {
        let mut limiter = Limiter::new(48_000);
        limiter.mono(5.0);
        for _ in 0..48_000 {
            limiter.mono(0.1);
        }
        assert_eq!(limiter.mono(0.1), 0.1);
    }
}
