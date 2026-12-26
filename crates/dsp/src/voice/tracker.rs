//! Pitch tracking with the normalised square difference (McLeod) on a decimated signal.

use crate::primitives::{dot, Filter, Shape};

pub(super) const MIN_HZ: f32 = 60.0;
const MAX_HZ: f32 = 1000.0;

const TARGET_RATE: f32 = 12_000.0;
const BAND_HZ: f32 = 1_100.0;
const WINDOW_S: f32 = 0.016;
const HOP_S: f32 = 0.003;
/// Below this level (about -64 dBFS) nothing counts as voice.
const FLOOR: f32 = 6e-4;
const VOICED_ON: f32 = 0.62;
const VOICED_OFF: f32 = 0.45;
const VOICED_ON_HIGH: f32 = 0.85;
const HIGH_VOICE_HZ: f32 = 420.0;
/// The first peak this close to the best one wins, which avoids picking a multiple of the period.
const FIRST_PEAK: f32 = 0.88;
const CONTINUITY_BONUS: f32 = 1.12;

const RING: usize = 2048;

/// Low-passed, decimated copy of the input plus the current pitch estimate.
pub(super) struct Tracker {
    decimation: usize,
    until_sample: usize,
    band: [Filter; 2],
    /// Group delay of the band filter, in input samples.
    band_delay: f64,
    skew: f32,
    ring: Vec<f32>,
    /// Decimated samples received so far.
    count: i64,

    hop: usize,
    until_frame: usize,
    window: usize,
    min_lag: usize,
    max_lag: usize,
    suspicious_lag: usize,
    frame: Vec<f32>,
    similarity: Vec<f32>,

    period: Option<f32>,
    /// What the last frame suggested, believed or not.
    candidate: Option<f32>,
}

impl Tracker {
    pub fn new(sample_rate: f32) -> Self {
        let decimation = (sample_rate / TARGET_RATE).round().max(1.0) as usize;
        let rate = sample_rate / decimation as f32;
        let window = (WINDOW_S * rate) as usize / 8 * 8;
        let max_lag = (rate / MIN_HZ).ceil() as usize + 1;
        Self {
            decimation,
            until_sample: decimation,
            band: Filter::BUTTERWORTH_4
                .map(|q| Filter::new(Shape::LowPass, sample_rate, BAND_HZ, q, 0.0)),
            band_delay: f64::from(
                Filter::BUTTERWORTH_4.iter().map(|q| 1.0 / q).sum::<f32>()
                    / (std::f32::consts::TAU * BAND_HZ)
                    * sample_rate,
            ),
            skew: 0.0,
            ring: vec![0.0; RING],
            count: 0,
            hop: (HOP_S * rate).round() as usize,
            until_frame: 1,
            window,
            min_lag: (rate / MAX_HZ).floor() as usize,
            max_lag,
            suspicious_lag: (rate / HIGH_VOICE_HZ) as usize,
            frame: vec![0.0; window + max_lag + 1],
            similarity: vec![0.0; max_lag + 2],
            period: None,
            candidate: None,
        }
    }

    pub fn reset(&mut self) {
        self.band.iter_mut().for_each(Filter::reset);
        self.ring.fill(0.0);
        self.count = 0;
        self.until_sample = self.decimation;
        self.until_frame = 1;
        self.period = None;
        self.candidate = None;
    }

    pub fn push(&mut self, x: f32) {
        let y = self.band.iter_mut().fold(x, |x, filter| filter.next(x));
        self.until_sample -= 1;
        if self.until_sample > 0 {
            return;
        }
        self.until_sample = self.decimation;
        self.ring[self.count as usize % RING] = y;
        self.count += 1;
        self.until_frame -= 1;
        if self.until_frame == 0 {
            self.until_frame = self.hop;
            self.estimate();
        }
    }

    /// Current period in input samples, or `None` when the sound is not voiced.
    pub fn period(&self) -> Option<f32> {
        self.period.map(|lag| lag * self.decimation as f32)
    }

    /// Finds the strongest low-passed peak within `reach` input samples of `centre`, preferring
    /// peaks close to the centre by `pull`. `polarity` selects positive or negative peaks.
    pub fn find_pulse(&self, centre: f64, reach: f32, pull: f32, polarity: f32) -> f64 {
        let step = self.decimation as f64;
        let to_index = |time: f64| (time + self.band_delay) / step - 1.0;
        let (middle, reach) = (to_index(centre), f64::from(reach) / step);
        let first = (middle - reach).ceil() as i64;
        let last = ((middle + reach).floor() as i64).min(self.count - 2);
        let at = |i: i64| polarity * self.ring[i.rem_euclid(RING as i64) as usize];

        let peak = (first..=last).map(at).fold(1e-9, f32::max);
        let score = |i: i64| {
            let distance = ((i as f64 - middle) / reach) as f32;
            at(i) / peak - pull * distance * distance
        };
        let Some(best) = (first..=last).max_by(|&a, &b| score(a).total_cmp(&score(b))) else {
            return centre;
        };
        let (a, b, c) = (at(best - 1), at(best), at(best + 1));
        let curve = a - 2.0 * b + c;
        let offset = if curve < 0.0 { (0.5 * (a - c) / curve).clamp(-0.5, 0.5) } else { 0.0 };
        (best as f64 + f64::from(offset) + 1.0) * step - self.band_delay
    }

    /// Whether the pulses of this voice point up (1) or down (-1).
    pub fn polarity(&self) -> f32 {
        if self.skew < 0.0 {
            -1.0
        } else {
            1.0
        }
    }

    fn estimate(&mut self) {
        let start = self.count - self.frame.len() as i64;
        for (i, slot) in self.frame.iter_mut().enumerate() {
            *slot = self.ring[(start + i as i64).rem_euclid(RING as i64) as usize];
        }
        let found = self.find_period();
        let near = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => (0.7..1.45).contains(&(a / b)),
            _ => false,
        };
        // Where a voice starts, or seems to jump an octave, one frame alone proves nothing.
        if found.is_none() || near(found, self.period) || near(found, self.candidate) {
            self.period = found;
        }
        self.candidate = found;
    }

    fn find_period(&mut self) -> Option<f32> {
        let origin = self.frame.len() - self.window;
        let recent = &self.frame[origin..];
        let energy = dot(recent, recent);
        let cubes: f32 = recent.iter().map(|x| x * x * x).sum();
        self.skew += 0.05 * (cubes / (energy * energy.sqrt() + 1e-9) - self.skew);
        if energy < FLOOR * FLOOR * self.window as f32 {
            return None;
        }

        let mut lagged_energy = energy;
        for lag in 1..=self.max_lag {
            let from = origin - lag;
            let entering = self.frame[from];
            let leaving = self.frame[from + self.window];
            lagged_energy = (lagged_energy + entering * entering - leaving * leaving).max(0.0);
            let lagged = &self.frame[from..from + self.window];
            self.similarity[lag] = 2.0 * dot(recent, lagged) / (energy + lagged_energy + 1e-12);
        }

        let previous = self.period;
        let weigh = |lag: usize, value: f32| match previous {
            Some(p) if (lag as f32 / p - 1.0).abs() < 0.15 => value * CONTINUITY_BONUS,
            _ => value,
        };
        let is_peak = |s: &[f32], lag: usize| s[lag] > s[lag - 1] && s[lag] >= s[lag + 1];
        let s = &self.similarity[..=self.max_lag];
        // The similarity starts at 1 for lag 0; peaks only count after it first dips below zero
        // or, for very low voices, below half.
        let first = (2..self.max_lag).find(|&lag| s[lag] < 0.5)?.max(self.min_lag);
        let peaks = || (first.max(2)..self.max_lag).filter(|&lag| is_peak(s, lag));
        let best = peaks().map(|lag| weigh(lag, s[lag])).fold(0.0, f32::max);
        let lag = peaks().find(|&lag| weigh(lag, s[lag]) >= FIRST_PEAK * best)?;

        let threshold = match previous {
            Some(_) => VOICED_OFF,
            // The first pulse of a low voice rings like a short, high note.
            None if lag < self.suspicious_lag => VOICED_ON_HIGH,
            None => VOICED_ON,
        };
        if s[lag] < threshold {
            return None;
        }
        let (a, b, c) = (s[lag - 1], s[lag], s[lag + 1]);
        Some(lag as f32 + 0.5 * (a - c) / (a - 2.0 * b + c).min(-1e-9))
    }
}
