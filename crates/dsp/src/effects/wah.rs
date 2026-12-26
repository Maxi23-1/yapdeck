use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{Envelope, Lfo, Ramp, Svf};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "wah",
    name: "Wah",
    about: "A filter that opens and closes like a mouth, by itself or with your voice.",
    group: "Tone",
    params: &[
        ParamSpec::choice("follow", "Moves with", &["Speed", "Your voice"], 0.0),
        ParamSpec::new("freq", "Centre", (150.0, 4000.0), 700.0, 10.0, "Hz").log(),
        ParamSpec::new("range", "Range", (0.0, 4.0), 1.5, 0.1, "oct"),
        ParamSpec::new("rate", "Speed", (0.05, 12.0), 1.5, 0.05, "Hz").log(),
        ParamSpec::new("resonance", "Resonance", (0.5, 12.0), 3.0, 0.1, "Q").log(),
        ParamSpec::percent("mix", "Mix", 80.0),
    ],
};

/// Samples between filter updates; often enough to sound continuous.
const RETUNE_EVERY: usize = 4;

struct Wah {
    sample_rate: f32,
    follow: bool,
    freq: f32,
    range: f32,
    resonance: f32,
    lfo: Lfo,
    level: Envelope,
    filter: Svf,
    until_retune: usize,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Wah {
        sample_rate: context.sample_rate,
        follow: false,
        freq: 700.0,
        range: 1.0,
        resonance: 3.0,
        lfo: Lfo::default(),
        level: Envelope::new(context.sample_rate, 0.008, 0.12),
        filter: Svf::default(),
        until_retune: 0,
        mix: Ramp::new(1.0),
    })
}

impl Effect for Wah {
    fn configure(&mut self, params: &[f32]) {
        let &[follow, freq, range, rate, resonance, mix] = params else { return };
        self.follow = follow > 0.5;
        self.freq = freq;
        self.range = range;
        self.resonance = resonance;
        self.lfo.set(self.sample_rate, rate);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let level = self.level.next(*x);
            let wave = self.lfo.sine();
            if self.until_retune == 0 {
                self.until_retune = RETUNE_EVERY;
                let swing = if self.follow { (level * 6.0).min(1.0) * 2.0 - 1.0 } else { wave };
                let hz = self.freq * (swing * self.range * 0.5).exp2();
                self.filter.set(self.sample_rate, hz, self.resonance);
            }
            self.until_retune -= 1;
            let (low, band, _) = self.filter.next(*x);
            let wet = band * 1.6 + low * 0.35;
            *x += (wet - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.level.reset();
        self.filter.reset();
        self.mix.finish();
    }
}
