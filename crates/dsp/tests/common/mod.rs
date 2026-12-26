//! Test signals and measurements shared by the integration tests and the tuning examples.
#![allow(dead_code)]

use std::f32::consts::{PI, TAU};

/// Two-pole resonator with unity gain at its centre.
struct Formant {
    b: f32,
    a1: f32,
    a2: f32,
    z: [f32; 2],
}

impl Formant {
    fn new(rate: f32, hz: f32, bandwidth: f32) -> Self {
        let r = (-PI * bandwidth / rate).exp();
        let a1 = 2.0 * r * (TAU * hz / rate).cos();
        Self { b: 1.0 - a1 + r * r, a1, a2: -r * r, z: [0.0; 2] }
    }

    fn next(&mut self, x: f32) -> f32 {
        let y = self.b * x + self.a1 * self.z[0] + self.a2 * self.z[1];
        self.z = [y, self.z[0]];
        y
    }
}

pub struct Random(pub u32);

impl Random {
    pub fn white(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Vowel formants in Hz.
pub const VOWELS: [[f32; 4]; 5] = [
    [730.0, 1090.0, 2440.0, 3400.0],
    [530.0, 1840.0, 2480.0, 3500.0],
    [270.0, 2290.0, 3010.0, 3700.0],
    [570.0, 840.0, 2410.0, 3300.0],
    [300.0, 870.0, 2240.0, 3200.0],
];

/// Glottal pulses with jitter-free timing through formant filters. `pitch` maps seconds to Hz.
pub fn vowel(rate: f32, seconds: f32, formants: [f32; 4], pitch: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut filters = [80.0, 90.0, 120.0, 200.0]
        .iter()
        .zip(formants)
        .map(|(&bandwidth, hz)| Formant::new(rate, hz, bandwidth))
        .collect::<Vec<_>>();
    let mut random = Random(0x1234_5678);
    let mut phase = 0.0f64;
    let mut last = 0.0;
    let mut out: Vec<f32> = (0..(rate * seconds) as usize)
        .map(|i| {
            phase += f64::from(pitch(i as f32 / rate) / rate);
            phase -= phase.floor();
            // Rosenberg pulse, differentiated: lips radiate the change of the airflow.
            let p = phase as f32;
            let flow = if p < 0.4 {
                0.5 - 0.5 * (PI * p / 0.4).cos()
            } else if p < 0.56 {
                (PI * (p - 0.4) / 0.32).cos()
            } else {
                0.0
            };
            let source = (flow - last) * rate / 4000.0 + 0.004 * random.white();
            last = flow;
            filters.iter_mut().fold(source, |x, filter| filter.next(x))
        })
        .collect();
    normalize(&mut out, 0.3);
    out
}

pub fn normalize(audio: &mut [f32], peak: f32) {
    let max = audio.iter().fold(1e-9f32, |m, x| m.max(x.abs()));
    audio.iter_mut().for_each(|x| *x *= peak / max);
}

/// Something like a sentence: vowels with intonation, "s" and "t" noises, and pauses.
pub fn speech(rate: f32, seconds: f32) -> Vec<f32> {
    let total = (rate * seconds) as usize;
    let mut out = Vec::with_capacity(total + rate as usize);
    let mut random = Random(0xBEEF);
    let mut syllable = 0;
    while out.len() < total {
        let formants = VOWELS[syllable % VOWELS.len()];
        let base = 125.0 + 18.0 * ((syllable * 7) % 5) as f32;
        let length = 0.16 + 0.05 * ((syllable * 3) % 4) as f32;
        let mut sound = vowel(rate, length, formants, |t| {
            base * (1.0 + 0.12 * (1.0 - t / length)) * (1.0 + 0.01 * (TAU * 5.0 * t).sin())
        });
        let edge = 0.02 * rate;
        let count = sound.len() as f32;
        for (i, x) in sound.iter_mut().enumerate() {
            *x *= (i as f32 / edge).min((count - i as f32) / edge).min(1.0);
        }
        out.extend(sound);
        let mut previous = 0.0;
        let (hiss, level) = if syllable % 3 == 0 { (0.09, 0.05) } else { (0.02, 0.09) };
        let hiss = (hiss * rate) as usize;
        for i in 0..hiss {
            let white = random.white();
            let shape = (PI * i as f32 / hiss as f32).sin();
            out.push((white - previous) * level * shape);
            previous = white;
        }
        let pause = if syllable % 5 == 4 { 0.25 } else { 0.03 };
        out.extend((0..(pause * rate) as usize).map(|_| 0.0));
        syllable += 1;
    }
    out.truncate(total);
    out
}

pub fn rms(audio: &[f32]) -> f32 {
    (audio.iter().map(|x| x * x).sum::<f32>() / audio.len().max(1) as f32).sqrt()
}

pub fn db(gain: f32) -> f32 {
    20.0 * gain.max(1e-9).log10()
}

/// Integrated loudness in LUFS (ITU-R BS.1770), mono.
pub fn loudness(audio: &[f32], rate: f32) -> f32 {
    let weighted = k_weight(audio, rate);
    let block = (0.4 * rate) as usize;
    let powers: Vec<f32> = if weighted.len() < block {
        vec![weighted.iter().map(|x| x * x).sum::<f32>() / weighted.len().max(1) as f32]
    } else {
        weighted
            .windows(block)
            .step_by(block / 4)
            .map(|w| w.iter().map(|x| x * x).sum::<f32>() / block as f32)
            .collect()
    };
    let lufs = |power: f32| -0.691 + 10.0 * power.max(1e-12).log10();
    let mean = |gate: f32| {
        let kept: Vec<f32> = powers.iter().copied().filter(|&p| lufs(p) > gate).collect();
        kept.iter().sum::<f32>() / kept.len().max(1) as f32
    };
    let relative = lufs(mean(-70.0)) - 10.0;
    lufs(mean(relative.max(-70.0)))
}

fn k_weight(audio: &[f32], rate: f32) -> Vec<f32> {
    let shelf = {
        let (hz, gain, q) = (1_681.974_5_f64, 3.999_843_8_f64, 0.707_175_2_f64);
        let k = (std::f64::consts::PI * hz / f64::from(rate)).tan();
        let high = 10f64.powf(gain / 20.0);
        let band = high.powf(0.499_666_77);
        let a0 = 1.0 + k / q + k * k;
        [
            (high + band * k / q + k * k) / a0,
            2.0 * (k * k - high) / a0,
            (high - band * k / q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        ]
    };
    let high_pass = {
        let (hz, q) = (38.135_47_f64, 0.500_327_f64);
        let k = (std::f64::consts::PI * hz / f64::from(rate)).tan();
        let a0 = 1.0 + k / q + k * k;
        [1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0]
    };
    let mut state = [[0.0f64; 2]; 2];
    audio
        .iter()
        .map(|&x| {
            let mut y = f64::from(x);
            for (c, z) in [shelf, high_pass].iter().zip(&mut state) {
                let out = c[0] * y + z[0];
                z[0] = c[1] * y - c[3] * out + z[1];
                z[1] = c[2] * y - c[4] * out;
                y = out;
            }
            y as f32
        })
        .collect()
}
