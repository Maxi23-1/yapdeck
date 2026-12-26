use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{soft_clip, DelayLine, Lfo, Noise, OnePole, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "tape",
    name: "Wobbly tape",
    about: "A worn cassette with tired motors that sometimes give up.",
    group: "Movement",
    params: &[
        ParamSpec::percent("wow", "Slow wobble", 40.0),
        ParamSpec::percent("flutter", "Fast wobble", 25.0),
        ParamSpec::percent("wear", "Wear", 40.0),
        ParamSpec::new("stalls", "Motor stalls", (0.0, 60.0), 0.0, 1.0, "/min"),
    ],
};

const WOW_HZ: f32 = 0.55;
const FLUTTER_HZ: f32 = 7.3;
const WOW_SWING_S: f32 = 0.012;
const FLUTTER_SWING_S: f32 = 0.000_35;
const STALL_S: f32 = 0.75;
const RECOVER_S: f32 = 0.03;

struct Tape {
    sample_rate: f32,
    line: DelayLine,
    wow: (Lfo, Ramp),
    flutter: (Lfo, Ramp),
    drift: OnePole,
    noise: Noise,
    drive: Ramp,
    head: [OnePole; 2],
    stall_chance: f32,
    stall: Stall,
}

/// The motor slows to a stop, then the tape jumps back to now under a short crossfade.
#[derive(Clone, Copy, Default)]
struct Stall {
    progress: Option<f32>,
    lag: f32,
    recovery: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let rate = context.sample_rate;
    let mut wow = Lfo::default();
    wow.set(rate, WOW_HZ);
    let mut flutter = Lfo::default();
    flutter.set(rate, FLUTTER_HZ);
    Box::new(Tape {
        sample_rate: rate,
        line: DelayLine::new(((STALL_S + 0.05) * rate) as usize),
        wow: (wow, Ramp::new(0.0)),
        flutter: (flutter, Ramp::new(0.0)),
        drift: OnePole::new(rate, 1.2),
        noise: Noise::new(1234),
        drive: Ramp::new(1.0),
        head: [OnePole::default(); 2],
        stall_chance: 0.0,
        stall: Stall::default(),
    })
}

impl Stall {
    /// Returns the extra delay of the tape and how much of the live signal is back.
    #[inline]
    fn advance(&mut self, sample_rate: f32) -> (f32, f32) {
        if let Some(progress) = &mut self.progress {
            *progress += 1.0 / (STALL_S * sample_rate);
            self.lag += (*progress * *progress).min(1.0);
            if *progress >= 1.0 {
                self.progress = None;
                self.recovery = 1.0;
            }
            return (self.lag, 0.0);
        }
        if self.recovery > 0.0 {
            self.recovery = (self.recovery - 1.0 / (RECOVER_S * sample_rate)).max(0.0);
            self.lag += 1.0;
            return (self.lag, 1.0 - self.recovery);
        }
        self.lag = 0.0;
        (0.0, 1.0)
    }
}

impl Effect for Tape {
    fn configure(&mut self, params: &[f32]) {
        let &[wow, flutter, wear, stalls] = params else { return };
        let square = |percent: f32| (percent / 100.0).powi(2);
        self.wow.1.set(square(wow) * WOW_SWING_S * self.sample_rate);
        self.flutter.1.set(square(flutter) * FLUTTER_SWING_S * self.sample_rate);
        self.drive.set(1.0 + 5.0 * wear / 100.0);
        for filter in &mut self.head {
            filter.set(self.sample_rate, 18_000.0 * (1.0 - 0.85 * wear / 100.0));
        }
        self.stall_chance = stalls / 60.0 / self.sample_rate;
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            self.line.push(*x);
            let drift = self.drift.low(self.noise.white()) * 40.0;
            let wow = self.wow.1.next() * (2.0 + self.wow.0.sine() + drift.clamp(-1.0, 1.0));
            let flutter = self.flutter.1.next() * (1.0 + self.flutter.0.sine());
            let delay = 1.0 + wow + flutter;

            let idle = self.stall.progress.is_none() && self.stall.recovery == 0.0;
            if idle && self.noise.unit() < self.stall_chance {
                self.stall.progress = Some(0.0);
            }
            let (lag, live) = self.stall.advance(self.sample_rate);
            let mut y = self.line.read(delay) * live;
            if live < 1.0 {
                y += self.line.read(delay + lag) * (1.0 - live);
            }
            let drive = self.drive.next();
            let saturated = soft_clip(y * drive) / drive.sqrt();
            *x = self.head.iter_mut().fold(saturated, |x, filter| filter.low(x));
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.drift.reset();
        self.head.iter_mut().for_each(OnePole::reset);
        self.stall = Stall::default();
        self.wow.1.finish();
        self.flutter.1.finish();
        self.drive.finish();
    }
}
