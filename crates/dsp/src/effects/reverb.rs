use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{Filter, DelayLine, Lfo, OnePole, Ramp, Shape};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "reverb",
    name: "Reverb",
    about: "Places you in a room, from a bathroom to a cathedral.",
    group: "Space",
    params: &[
        ParamSpec::percent("size", "Size", 45.0),
        ParamSpec::new("decay", "Decay", (0.1, 15.0), 1.6, 0.1, "s").log(),
        ParamSpec::new("damping", "Damping", (800.0, 16000.0), 5500.0, 100.0, "Hz").log(),
        ParamSpec::new("predelay", "Pre-delay", (0.0, 200.0), 12.0, 1.0, "ms"),
        ParamSpec::percent("mix", "Mix", 30.0),
    ],
};

const LINES: usize = 8;
/// Loop lengths at full size, mutually prime in samples at 48 kHz so echoes do not pile up.
const LENGTHS_S: [f32; LINES] =
    [0.043_10, 0.049_94, 0.056_35, 0.062_98, 0.069_52, 0.077_81, 0.085_73, 0.095_44];
const SMALLEST: f32 = 0.10;
const DIFFUSERS_S: [f32; 4] = [0.004_77, 0.003_60, 0.012_73, 0.009_30];
const DIFFUSION: f32 = 0.62;
/// Early reflections as (delay at full size, level).
const EARLY: [(f32, f32); 5] =
    [(0.011, 0.55), (0.019, -0.45), (0.031, 0.38), (0.043, -0.30), (0.061, 0.24)];
const MODULATED: usize = 4;
const LONGEST_PREDELAY_S: f32 = 0.2;

struct Reverb {
    sample_rate: f32,
    input: DelayLine,
    predelay: Ramp,
    scale: Ramp,
    diffusers: [(DelayLine, f32); 4],
    lines: [Line; LINES],
    lfos: [Lfo; MODULATED],
    low_cut: Filter,
    level: Ramp,
    mix: Ramp,
    /// Decorrelates the right channel of stereo clips.
    flip: f32,
}

struct Line {
    delay: DelayLine,
    /// Length at full size, in samples.
    full: f32,
    decay: f32,
    damping: OnePole,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let rate = context.sample_rate;
    let stretch = 1.0 + 0.037 * context.channel as f32;
    let mut lfos = std::array::from_fn(|i| Lfo::at(i as f32 * 0.25));
    for (i, lfo) in lfos.iter_mut().enumerate() {
        lfo.set(rate, 0.31 + 0.17 * i as f32);
    }
    Box::new(Reverb {
        sample_rate: rate,
        input: DelayLine::new(((LONGEST_PREDELAY_S + 0.07) * rate) as usize),
        predelay: Ramp::new(1.0),
        scale: Ramp::new(1.0),
        diffusers: DIFFUSERS_S.map(|s| {
            let length = (s * stretch * rate).round();
            (DelayLine::new(length as usize + 2), length)
        }),
        lines: LENGTHS_S.map(|s| {
            let full = s * stretch * rate;
            Line {
                delay: DelayLine::new(full as usize + 64),
                full,
                decay: 0.0,
                damping: OnePole::default(),
            }
        }),
        lfos,
        low_cut: Filter::new(Shape::HighPass, rate, 140.0, 0.7, 0.0),
        level: Ramp::new(1.0),
        mix: Ramp::new(0.0),
        flip: if context.channel == 0 { 1.0 } else { -1.0 },
    })
}

impl Effect for Reverb {
    fn configure(&mut self, params: &[f32]) {
        let &[size, decay, damping, predelay, mix] = params else { return };
        let scale = SMALLEST + (1.0 - SMALLEST) * (size / 100.0).powf(1.3);
        self.scale.set(scale);
        let mut energy = 0.0;
        for line in &mut self.lines {
            line.decay = 10f32.powf(-3.0 * line.full * scale / (self.sample_rate * decay));
            line.damping.set(self.sample_rate, damping);
            energy += 1.0 / (1.0 - line.decay * line.decay);
        }
        // Long decays pile up energy; scaling by it keeps `mix` meaning the same everywhere.
        self.level.set(1.6 / (energy / LINES as f32).sqrt());
        self.predelay.set((predelay / 1000.0 * self.sample_rate).max(1.0));
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            self.input.push(*x);
            let predelay = self.predelay.next();
            let scale = self.scale.next();
            let mut early = 0.0;
            for (seconds, gain) in EARLY {
                early += gain * self.input.read(predelay + seconds * scale * self.sample_rate);
            }

            let mut diffuse = self.low_cut.next(self.input.read(predelay));
            for (line, length) in &mut self.diffusers {
                let delayed = line.tap(*length as usize - 1);
                let y = delayed - DIFFUSION * diffuse;
                line.push(diffuse + DIFFUSION * y);
                diffuse = y;
            }

            let mut taps = [0.0; LINES];
            for (i, line) in self.lines.iter_mut().enumerate() {
                let sway = if i < MODULATED { 6.0 + 6.0 * self.lfos[i].sine() } else { 0.0 };
                let tap = line.delay.read(line.full * scale + sway);
                taps[i] = line.damping.low(tap) * line.decay;
            }
            // Householder reflection: mixes every line into every other without losing energy.
            let shared = taps.iter().sum::<f32>() * (2.0 / LINES as f32);
            let mut late = 0.0;
            for (i, line) in self.lines.iter_mut().enumerate() {
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                line.delay.push(taps[i] - shared + diffuse * sign * 0.5);
                late += taps[i] * if i % 4 < 2 { 1.0 } else { self.flip * sign };
            }

            let wet = early * 0.5 + late * self.level.next();
            let mix = self.mix.next();
            // Dry stays at full level up to the middle, so small amounts never thin the voice.
            *x = *x * (2.0 - 2.0 * mix).min(1.0) + wet * (2.0 * mix).min(1.0);
        }
    }

    fn reset(&mut self) {
        self.input.clear();
        self.low_cut.reset();
        self.diffusers.iter_mut().for_each(|(line, _)| line.clear());
        for line in &mut self.lines {
            line.delay.clear();
            line.damping.reset();
        }
        for ramp in [&mut self.predelay, &mut self.scale, &mut self.level, &mut self.mix] {
            ramp.finish();
        }
    }
}
