//! One small synthesiser per place. Every bed is tuned to about -16 LUFS at full level.

use std::f32::consts::TAU;

use crate::primitives::{soft_clip, Lfo, Noise, OnePole, Oscillator, Svf};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Bed {
    Rain,
    Wind,
    Static,
    Vinyl,
    Hum,
    Bubbles,
    Engine,
    Crowd,
    Campfire,
    Night,
}

impl Bed {
    pub const ALL: [Self; 10] = [
        Self::Rain,
        Self::Wind,
        Self::Static,
        Self::Vinyl,
        Self::Hum,
        Self::Bubbles,
        Self::Engine,
        Self::Crowd,
        Self::Campfire,
        Self::Night,
    ];
}

const DROPS: usize = 12;
const TALKERS: usize = 7;

/// State for every bed, so that switching needs no allocation.
pub(super) struct Kit {
    rate: f32,
    noise: Noise,
    drops: [Drop; DROPS],
    next_drop: usize,
    talkers: [Talker; TALKERS],
    filters: [Svf; 3],
    slow: [OnePole; 3],
    dark: OnePole,
    lfos: [Lfo; 3],
    engine: Oscillator,
    /// Samples until filters that move slowly are retuned.
    until_retune: u32,
}

impl Kit {
    pub fn new(rate: f32, channel: usize) -> Self {
        let mut noise = Noise::new(9001 + channel as u32);
        Self {
            rate,
            drops: [Drop::default(); DROPS],
            next_drop: 0,
            talkers: std::array::from_fn(|_| Talker::new(rate, &mut noise)),
            filters: [Svf::default(); 3],
            slow: [0.35, 0.9, 2.7].map(|hz| OnePole::new(rate, hz)),
            dark: OnePole::new(rate, 180.0),
            lfos: [Lfo::default(), Lfo::at(0.3), Lfo::at(0.7)],
            engine: Oscillator::default(),
            until_retune: 0,
            noise,
        }
    }

    #[inline]
    pub fn next(&mut self, bed: Bed) -> f32 {
        let retune = self.until_retune == 0;
        self.until_retune = if retune { 31 } else { self.until_retune - 1 };
        // The factors bring every place to the same perceived loudness.
        match bed {
            Bed::Rain => 0.89 * self.rain(retune),
            Bed::Wind => 0.85 * self.wind(retune),
            Bed::Static => 0.81 * self.radio_static(retune),
            Bed::Vinyl => 1.91 * self.vinyl(retune),
            Bed::Hum => 0.86 * self.hum(retune),
            Bed::Bubbles => 1.05 * self.bubbles(),
            Bed::Engine => 0.88 * self.engine(retune),
            Bed::Crowd => 1.41 * self.crowd(),
            Bed::Campfire => 1.11 * self.campfire(),
            Bed::Night => 0.61 * self.night(retune),
        }
    }

    /// Slowly wandering value around -1..1; higher indices move faster.
    #[inline]
    fn wander(&mut self, index: usize) -> f32 {
        const NORMALISE: [f32; 3] = [210.0, 130.0, 75.0];
        let white = self.noise.white();
        let scale = NORMALISE[index] * (self.rate / 48_000.0).sqrt();
        soft_clip(self.slow[index].low(white) * scale)
    }

    fn drop(&mut self, drop: Drop) {
        self.next_drop = (self.next_drop + 1) % DROPS;
        self.drops[self.next_drop] = drop;
    }

    #[inline]
    fn ring_drops(&mut self) -> f32 {
        self.drops.iter_mut().filter(|d| d.level > 1e-4).map(Drop::next).sum()
    }

    /// True on average `hz` times per second.
    #[inline]
    fn chance(&mut self, hz: f32) -> bool {
        self.noise.unit() < hz / self.rate
    }

    fn rain(&mut self, retune: bool) -> f32 {
        if retune {
            let gust = self.wander(0);
            self.filters[0].set(self.rate, 2600.0 + 500.0 * gust, 0.5);
            self.filters[1].set(self.rate, 500.0, 0.6);
        }
        if self.chance(55.0) {
            let (hz, level) = (self.noise.range(1800.0, 6500.0), self.noise.unit());
            self.drop(Drop::new(self.rate, hz, 0.75, 0.006, 0.45 * level * level));
        }
        let white = self.noise.white();
        let (low, band, high) = self.filters[0].next(white);
        let roof = self.filters[1].next(low).1;
        band * 0.38 + high * 0.10 + roof * 0.6 + self.ring_drops()
    }

    fn wind(&mut self, retune: bool) -> f32 {
        let gust = 0.5 + 0.5 * self.wander(1);
        if retune {
            self.filters[0].set(self.rate, 180.0 + 380.0 * gust, 1.6);
            self.filters[1].set(self.rate, 420.0 + 900.0 * gust * gust, 7.0);
        }
        let white = self.noise.white();
        let body = self.filters[0].next(white).1;
        let whistle = self.filters[1].next(white).1;
        (body * 3.6 + whistle * 1.6 * gust) * (0.25 + 0.75 * gust)
    }

    fn radio_static(&mut self, retune: bool) -> f32 {
        let fading = 0.5 + 0.5 * self.wander(2);
        if retune {
            self.filters[0].set(self.rate, 1900.0, 0.6);
            self.lfos[0].set(self.rate, 900.0 + 700.0 * fading);
        }
        if self.chance(14.0) {
            let level = self.noise.unit();
            self.drop(Drop::new(self.rate, 1400.0, 1.0, 0.002, 1.1 * level));
        }
        let hiss = self.filters[0].next(self.noise.white()).1;
        let whistle = self.lfos[0].sine() * 0.035 * fading;
        hiss * (0.42 + 0.32 * fading) + whistle + self.ring_drops()
    }

    fn vinyl(&mut self, retune: bool) -> f32 {
        if retune {
            self.filters[0].set(self.rate, 45.0, 0.9);
            self.lfos[0].set(self.rate, 0.555);
        }
        // Scratches come back once per turn of the record.
        let turn = self.lfos[0].advance();
        let scratched = if turn < 0.08 { 60.0 } else { 9.0 };
        if self.chance(scratched) {
            let (hz, level) = (self.noise.range(1200.0, 5200.0), self.noise.unit());
            self.drop(Drop::new(self.rate, hz, 0.9, 0.0011, 2.6 * level.powi(3)));
        }
        let white = self.noise.white();
        let rumble = self.filters[0].next(white).0;
        white * 0.018 + rumble * 2.4 + self.ring_drops()
    }

    fn hum(&mut self, retune: bool) -> f32 {
        if retune {
            self.lfos[0].set(self.rate, 50.0);
        }
        let phase = self.lfos[0].advance() * TAU;
        let buzz = [(1.0, 0.16), (2.0, 0.22), (3.0, 0.05), (4.0, 0.09), (6.0, 0.05), (12.0, 0.025)];
        let hum: f32 = buzz.iter().map(|(n, level)| level * (phase * n).sin()).sum();
        hum * 1.15 + self.noise.white() * 0.004
    }

    fn bubbles(&mut self) -> f32 {
        if self.chance(9.0) {
            let hz = self.noise.range(280.0, 1300.0);
            let level = self.noise.range(0.15, 0.7);
            self.drop(Drop::new(self.rate, hz, 1.9, 0.045, level));
        }
        let water = self.dark.low(self.noise.white());
        water * 1.1 + self.ring_drops()
    }

    fn engine(&mut self, retune: bool) -> f32 {
        let load = self.wander(1);
        if retune {
            self.engine.set(self.rate, 34.0 + 3.0 * load);
            self.filters[0].set(self.rate, 150.0, 1.4);
            self.filters[1].set(self.rate, 620.0 + 120.0 * load, 2.0);
        }
        let firing = self.engine.saw();
        // Uneven combustion: noise that comes in bursts, once per stroke.
        let burst = self.noise.white() * (0.5 - 0.5 * firing).powi(3);
        let source = firing + burst * 1.5;
        soft_clip(self.filters[0].next(source).0 * 0.55 + self.filters[1].next(source).1 * 0.22)
    }

    fn crowd(&mut self) -> f32 {
        let mut sum = 0.0;
        for talker in &mut self.talkers {
            sum += talker.next(&mut self.noise);
        }
        let murmur = self.dark.low(self.noise.white());
        sum * 0.42 + murmur * 0.5
    }

    fn campfire(&mut self) -> f32 {
        if self.chance(11.0) {
            let (hz, level) = (self.noise.range(900.0, 4200.0), self.noise.unit());
            let ring = self.noise.range(0.001, 0.007);
            self.drop(Drop::new(self.rate, hz, 0.8, ring, 2.2 * level.powi(3)));
        }
        let flame = 0.6 + 0.4 * self.wander(2);
        self.dark.low(self.noise.white()) * 2.6 * flame + self.ring_drops()
    }

    fn night(&mut self, retune: bool) -> f32 {
        if retune {
            self.lfos[0].set(self.rate, 1.35);
            self.lfos[1].set(self.rate, 1.02);
            self.lfos[2].set(self.rate, 4350.0);
        }
        // Three chirps, then a rest, from two crickets.
        let chirp = |phase: f32| {
            let inside = phase * 7.0;
            if inside < 3.0 {
                (inside.fract() * TAU * 0.5).sin().powi(2)
            } else {
                0.0
            }
        };
        let near = chirp(self.lfos[0].advance());
        let far = chirp(self.lfos[1].advance());
        let tone = self.lfos[2].sine();
        let air = self.dark.low(self.noise.white());
        tone * (near * 0.55 + far * 0.18) + air * 0.6
    }
}

/// A short ringing tone: a raindrop, a crackle or a bubble.
#[derive(Clone, Copy, Default)]
struct Drop {
    level: f32,
    fade: f32,
    phase: f32,
    step: f32,
    /// Growth of the pitch per sample.
    bend: f32,
}

impl Drop {
    /// `bend` is the pitch at the end relative to the start.
    fn new(rate: f32, hz: f32, bend: f32, ring_s: f32, level: f32) -> Self {
        let length = ring_s * rate;
        Self {
            level,
            fade: (-1.0 / length).exp(),
            phase: 0.0,
            step: hz / rate,
            bend: bend.powf(1.0 / (3.0 * length)),
        }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        self.phase = (self.phase + self.step).fract();
        self.step *= self.bend;
        self.level *= self.fade;
        (self.phase * TAU).sin() * self.level
    }
}

/// Somebody mumbling at the next table: a buzz through two formants that change every syllable.
struct Talker {
    rate: f32,
    voice: Oscillator,
    pitch: f32,
    formants: [Svf; 2],
    envelope: OnePole,
    loudness: f32,
    left: f32,
}

impl Talker {
    fn new(rate: f32, noise: &mut Noise) -> Self {
        let mut talker = Self {
            rate,
            voice: Oscillator::at(noise.unit()),
            pitch: noise.range(95.0, 230.0),
            formants: [Svf::default(); 2],
            envelope: OnePole::new(rate, 9.0),
            loudness: 0.0,
            left: 0.0,
        };
        talker.say(noise);
        talker
    }

    fn say(&mut self, noise: &mut Noise) {
        self.left = noise.range(0.09, 0.28) * self.rate;
        self.loudness = if noise.unit() < 0.28 { 0.0 } else { noise.range(0.4, 1.0) };
        self.voice.set(self.rate, self.pitch * noise.range(0.85, 1.25));
        self.formants[0].set(self.rate, noise.range(280.0, 750.0), 4.0);
        self.formants[1].set(self.rate, noise.range(900.0, 2100.0), 6.0);
    }

    #[inline]
    fn next(&mut self, noise: &mut Noise) -> f32 {
        self.left -= 1.0;
        if self.left <= 0.0 {
            self.say(noise);
        }
        let source = self.voice.saw() * self.envelope.low(self.loudness);
        self.formants[0].next(source).1 + self.formants[1].next(source).1 * 0.6
    }
}
