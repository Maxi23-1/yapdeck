//! Band-by-band transfer of a voice's envelope onto another sound; shared by vocoder and whisper.

use std::f32::consts::PI;

use crate::primitives::{time_coefficient, Envelope, Filter, Noise, Shape};

pub(super) const BANDS: usize = 24;
const LOWEST_HZ: f32 = 95.0;
const HIGHEST_HZ: f32 = 9_000.0;
const STAGES: usize = 2;

/// Parallel fourth-order band-passes, laid out so the compiler can vectorise across bands.
#[derive(Clone)]
struct Bank {
    gain: [f32; BANDS],
    a1: [f32; BANDS],
    a2: [f32; BANDS],
    z1: [[f32; BANDS]; STAGES],
    z2: [[f32; BANDS]; STAGES],
}

fn band_hz(position: f32) -> f32 {
    LOWEST_HZ * (HIGHEST_HZ / LOWEST_HZ).powf(position / (BANDS as f32 - 1.0))
}

impl Bank {
    fn new() -> Self {
        Self {
            gain: [0.0; BANDS],
            a1: [0.0; BANDS],
            a2: [0.0; BANDS],
            z1: [[0.0; BANDS]; STAGES],
            z2: [[0.0; BANDS]; STAGES],
        }
    }

    fn tune(&mut self, sample_rate: f32, shift: f32) {
        // Two cascaded stages narrow the band, so each one is a little wider than its spacing.
        let spacing = band_hz(1.0) / band_hz(0.0);
        let q = 0.72 / (spacing.sqrt() - 1.0 / spacing.sqrt());
        for i in 0..BANDS {
            let hz = (band_hz(i as f32) * shift).clamp(20.0, sample_rate * 0.45);
            let (sin, cos) = (2.0 * PI * hz / sample_rate).sin_cos();
            let alpha = sin / (2.0 * q);
            self.gain[i] = alpha / (1.0 + alpha);
            self.a1[i] = -2.0 * cos / (1.0 + alpha);
            self.a2[i] = (1.0 - alpha) / (1.0 + alpha);
        }
    }

    fn reset(&mut self) {
        self.z1 = [[0.0; BANDS]; STAGES];
        self.z2 = [[0.0; BANDS]; STAGES];
    }

    #[inline]
    fn split(&mut self, x: f32) -> [f32; BANDS] {
        let mut signal = [x; BANDS];
        for stage in 0..STAGES {
            let (z1, z2) = (&mut self.z1[stage], &mut self.z2[stage]);
            for i in 0..BANDS {
                let input = self.gain[i] * signal[i];
                let y = input + z1[i];
                z1[i] = z2[i] - self.a1[i] * y;
                z2[i] = -input - self.a2[i] * y;
                signal[i] = y;
            }
        }
        signal
    }
}

pub(super) struct BandTransfer {
    sample_rate: f32,
    voice: Bank,
    carrier: Bank,
    voice_level: [f32; BANDS],
    carrier_level: [f32; BANDS],
    voice_speed: [f32; BANDS],
    carrier_speed: f32,
    /// Gain per band on top of the transferred envelope.
    pub tilt: [f32; BANDS],
    hiss: Hiss,
}

impl BandTransfer {
    pub fn new(sample_rate: f32) -> Self {
        let mut voice = Bank::new();
        voice.tune(sample_rate, 1.0);
        Self {
            sample_rate,
            carrier: voice.clone(),
            voice,
            voice_level: [0.0; BANDS],
            carrier_level: [0.0; BANDS],
            voice_speed: [1.0; BANDS],
            carrier_speed: time_coefficient(0.030, sample_rate),
            tilt: [1.0; BANDS],
            hiss: Hiss::new(sample_rate),
        }
    }

    /// `response_s` is how fast the bands follow the voice.
    pub fn configure(&mut self, response_s: f32, formant: f32) {
        self.carrier.tune(self.sample_rate, formant);
        for (i, speed) in self.voice_speed.iter_mut().enumerate() {
            // A band cannot be followed faster than its own oscillation without buzzing.
            let slowest = 1.2 / band_hz(i as f32);
            *speed = time_coefficient(response_s.max(slowest), self.sample_rate);
        }
    }

    pub fn reset(&mut self) {
        self.voice.reset();
        self.carrier.reset();
        self.voice_level = [0.0; BANDS];
        self.carrier_level = [0.0; BANDS];
        self.hiss.reset();
    }

    /// `carrier` should be around ±1. Consonants above the bands come back as noise, scaled by
    /// `sibilance`.
    #[inline]
    pub fn next(&mut self, voice: f32, carrier: f32, sibilance: f32) -> f32 {
        const QUIET: f32 = 0.004;
        let voice_bands = self.voice.split(voice);
        let carrier_bands = self.carrier.split(carrier);
        let mut sum = 0.0;
        for i in 0..BANDS {
            self.voice_level[i] +=
                (voice_bands[i].abs() - self.voice_level[i]) * self.voice_speed[i];
            self.carrier_level[i] +=
                (carrier_bands[i].abs() - self.carrier_level[i]) * self.carrier_speed;
            let gain = self.voice_level[i] / (self.carrier_level[i] + QUIET);
            sum += carrier_bands[i] * gain * self.tilt[i];
        }
        sum + self.hiss.next(voice) * sibilance
    }
}

/// Noise that follows the energy above the top band, where "s" and "t" live.
struct Hiss {
    detect: [Filter; 2],
    colour: Filter,
    level: Envelope,
    noise: Noise,
}

impl Hiss {
    fn new(sample_rate: f32) -> Self {
        Self {
            detect: Filter::BUTTERWORTH_4
                .map(|q| Filter::new(Shape::HighPass, sample_rate, 5_500.0, q, 0.0)),
            colour: Filter::new(Shape::HighPass, sample_rate, 5_500.0, 0.7, 0.0),
            level: Envelope::new(sample_rate, 0.002, 0.012),
            noise: Noise::new(91),
        }
    }

    fn reset(&mut self) {
        self.detect.iter_mut().for_each(Filter::reset);
        self.colour.reset();
        self.level.reset();
    }

    #[inline]
    fn next(&mut self, voice: f32) -> f32 {
        let high = self.detect.iter_mut().fold(voice, |x, filter| filter.next(x));
        self.colour.next(self.noise.white()) * self.level.next(high) * 1.6
    }
}
