use super::analysis::{Analysis, Mark};
use crate::effects::CONTROL_BLOCK;
use crate::primitives::{Noise, Ramp};

const GRAINS: usize = 24;
/// Longest fade-in of a grain; it covers the opening phase before the pulse.
const RISE_S: f32 = 0.005;
const SHORTEST_FADE_S: f32 = 0.001;
/// Moving the pitch moves the harmonics on or off the formants; this is how fast and how far the
/// loudness lost or gained that way is corrected.
const LEVELLING_S: f32 = 0.06;
const LEVELLING_RANGE: std::ops::RangeInclusive<f32> = 0.35..=6.0;

/// What to do with one voiced epoch.
#[derive(Clone, Copy)]
pub(crate) struct Grain {
    /// Distance to the next grain, in samples.
    pub period: f32,
    /// Playback speed of the grain, which scales its formants.
    pub formant: f32,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    active: bool,
    voiced: bool,
    /// When the pulse is heard, in input samples.
    start: f64,
    /// Where the pulse is in the input.
    source: f64,
    speed: f32,
    rise: f32,
    fall: f32,
    length: f32,
    gain: f32,
    /// Fades keep the power of unrelated material constant instead of its amplitude.
    equal_power: bool,
}

/// Overlap-adds grains taken from an [`Analysis`].
pub(crate) struct Synthesis {
    sample_rate: f32,
    voices: [Voice; GRAINS],
    /// When the next pulse is due, in input samples.
    next: f64,
    voiced: bool,
    noise: Noise,
    /// Correction applied to voiced grains.
    levelling: Ramp,
    levelling_on: bool,
    confidence: f32,
    /// Recent energy of the voice before and after, without the correction.
    energy: (f32, f32),
    /// The same, summed since the last control tick.
    fresh_energy: (f32, f32),
}

impl Synthesis {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            voices: [Voice::default(); GRAINS],
            next: 0.0,
            voiced: false,
            noise: Noise::new(3),
            levelling: Ramp::new(1.0),
            levelling_on: false,
            confidence: 0.0,
            energy: (0.0, 0.0),
            fresh_energy: (0.0, 0.0),
        }
    }

    pub fn reset(&mut self) {
        self.voices = [Voice::default(); GRAINS];
        self.next = 0.0;
        self.voiced = false;
        self.levelling = Ramp::new(1.0);
        self.levelling_on = false;
        self.confidence = 0.0;
        self.energy = (0.0, 0.0);
        self.fresh_energy = (0.0, 0.0);
    }

    /// Adds the resynthesised voice to `out`, which lines up with the block pushed last.
    /// `plan` decides pitch and formants for each voiced pulse; `unvoiced_formant` applies to
    /// everything else.
    pub fn render(
        &mut self,
        analysis: &Analysis,
        out: &mut [f32],
        unvoiced_formant: f32,
        mut plan: impl FnMut(&Mark) -> Grain,
    ) {
        if analysis.block_starts_at_tick(out.len()) {
            self.level();
        }
        let start = analysis.block_start(out.len());
        let end = (start + out.len() as i64) as f64;
        loop {
            let mark = analysis.nearest(self.next);
            let rise = self.rise(&mark);
            if self.next - f64::from(rise) >= end {
                break;
            }
            // Voicing found at the last moment can ask for a longer fade than there is time for.
            let shortest = rise.min(SHORTEST_FADE_S * self.sample_rate);
            self.next = self.next.max(start as f64 + f64::from(shortest));
            let fade_in = rise.min((self.next - start as f64) as f32);
            self.start_grain(analysis, &mark, (fade_in, rise), unvoiced_formant, &mut plan);
        }
        let mut voiced = [0.0; CONTROL_BLOCK];
        let voiced = &mut voiced[..out.len()];
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            voice.add(analysis, start, if voice.voiced { voiced } else { out });
        }
        for (i, (y, v)) in out.iter_mut().zip(voiced.iter()).enumerate() {
            if self.levelling_on {
                self.fresh_energy.0 += analysis.dry(start + i as i64).powi(2);
                self.fresh_energy.1 += v * v;
            }
            *y += v * self.levelling.next();
        }
    }

    /// Updates the loudness correction from what was heard during the last control block.
    fn level(&mut self) {
        self.levelling_on = self.voiced;
        let (input, output) = std::mem::take(&mut self.fresh_energy);
        if input == 0.0 {
            return;
        }
        let blend = CONTROL_BLOCK as f32 / (LEVELLING_S * self.sample_rate);
        self.energy.0 += (input - self.energy.0) * blend;
        self.energy.1 += (output - self.energy.1) * blend;
        let ratio = (self.energy.0 + 1e-9) / (self.energy.1 + 1e-9);
        let (low, high) = LEVELLING_RANGE.into_inner();
        // The first pulses say little about the voice, so the correction is phased in.
        self.confidence += (1.0 - self.confidence) * blend;
        self.levelling.set(1.0 + (ratio.sqrt().clamp(low, high) - 1.0) * self.confidence);
    }

    fn rise(&self, mark: &Mark) -> f32 {
        (0.5 * mark.period).min(RISE_S * self.sample_rate)
    }

    fn start_grain(
        &mut self,
        analysis: &Analysis,
        mark: &Mark,
        (rise, fall): (f32, f32),
        unvoiced_formant: f32,
        plan: &mut impl FnMut(&Mark) -> Grain,
    ) {
        let mut voice = Voice {
            active: true,
            voiced: mark.voiced,
            start: self.next,
            rise,
            fall,
            ..Voice::default()
        };
        self.voiced = mark.voiced;
        if mark.voiced {
            let grain = plan(mark);
            voice.source = mark.time;
            voice.speed = grain.formant;
            voice.length = mark.period / grain.formant;
            // Pulses closer together or shorter carry a different power; undo both.
            voice.gain = (grain.period / mark.period * grain.formant).sqrt();
            self.next += f64::from(grain.period);
        } else {
            let hop = f64::from(analysis.unvoiced_hop());
            // Grains read faster than they play overlap in the input; an uneven rhythm keeps that
            // from ringing like a comb filter.
            let usual = hop * f64::from(self.noise.range(0.7, 1.3));
            let length = analysis
                .voice_onset(self.next + 0.25 * hop, self.next + 1.6 * hop)
                .map_or(usual, |onset| onset - self.next);
            voice.source = self.next;
            voice.speed = unvoiced_formant;
            voice.length = length as f32;
            voice.gain = 1.0;
            voice.equal_power = (unvoiced_formant - 1.0).abs() > 0.01;
            self.next += length;
        }
        let slot = self.voices.iter().position(|v| !v.active).unwrap_or(0);
        self.voices[slot] = voice;
    }
}

impl Voice {
    fn add(&mut self, analysis: &Analysis, block_start: i64, out: &mut [f32]) {
        let offset = (block_start as f64 - self.start) as f32;
        let fall = self.fall.min(self.length);
        for (i, y) in out.iter_mut().enumerate() {
            let t = offset + i as f32;
            if t <= -self.rise || t >= self.length {
                continue;
            }
            let fade_in = smooth((t + self.rise) / self.rise);
            let fade_out = smooth((self.length - t) / fall);
            let mut window = fade_in * fade_out;
            if self.equal_power {
                window = window.sqrt();
            }
            let source = self.source + f64::from(t) * f64::from(self.speed);
            *y += analysis.read(source) * window * self.gain;
        }
        self.active = offset + (out.len() as f32) < self.length;
    }
}

/// Smoothstep: its two directions add up to one, like a raised cosine.
#[inline]
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
