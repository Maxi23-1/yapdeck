//! Sounds that no song brings along: what rises before a big moment, what hits on it, and what
//! falls after it. A snare of the song itself is used where there is one.

use crate::{
    bin::{Bin, Waste},
    Frame, RATE,
};
use std::{f32::consts::TAU, sync::Arc};

/// Noise and a tone that rise towards a big moment, or noise that falls after one.
pub struct Riser {
    seed: u32,
    level: f32,
    /// How far the rise has come, 0 to 1.
    pub at: f32,
    band: [Frame; 2],
    /// How loud the noise is, how loud the tone is against it, and the note it ends on, in hertz.
    pub hiss: f32,
    pub tone: f32,
    pub hertz: f32,
    tone_level: f32,
    turns: [f32; 2],
    /// Goes down by itself, by this much in a frame.
    fall: f32,
}

impl Riser {
    pub fn new() -> Self {
        Self {
            seed: 0x9e37_79b9,
            level: 0.0,
            at: 0.0,
            band: [[0.0; 2]; 2],
            hiss: 1.0,
            tone: 0.0,
            hertz: 440.0,
            tone_level: 0.0,
            turns: [0.0, 0.3],
            fall: 0.0,
        }
    }

    pub fn is_silent(&self) -> bool {
        self.level < 1e-4 && self.tone_level < 1e-4 && self.at == 0.0
    }

    /// Falls silent.
    pub fn rest(&mut self) {
        (self.at, self.tone, self.hiss) = (0.0, 0.0, 1.0);
    }

    /// Begins high and comes down in this many seconds.
    fn drop_from(&mut self, level: f32, seconds: f32) {
        self.at = level;
        self.fall = level / (seconds * RATE);
    }

    pub fn render(&mut self, out: &mut [Frame]) {
        if self.is_silent() {
            return;
        }
        let wanted = self.at * self.at * self.hiss * 0.24;
        let tone = self.at.powf(1.5) * self.tone * 0.07;
        let hertz = 300.0 * (9000.0f32 / 300.0).powf(self.at);
        let g = (std::f32::consts::PI * hertz / RATE).tan();
        const K: f32 = 0.75;
        let a = 1.0 / (1.0 + g * (g + K));
        // Two octaves up, the last one in the second half.
        let note = self.hertz * 2f32.powf(2.0 * self.at - 2.0);
        let steps = [note * 0.997 / RATE, note * 1.003 / RATE];
        let has_tone = tone > 0.0 || self.tone_level > 1e-4;
        for frame in out.iter_mut() {
            self.level += (wanted - self.level) * 0.002;
            self.tone_level += (tone - self.tone_level) * 0.002;
            for (side, sample) in frame.iter_mut().enumerate() {
                let white = white(&mut self.seed);
                let [z1, z2] = [self.band[0][side], self.band[1][side]];
                let high = (white - (g + K) * z1 - z2) * a;
                let band = g * high + z1;
                let low = g * band + z2;
                self.band[0][side] = g * high + band;
                self.band[1][side] = g * band + low;
                *sample += (band + high * 0.25) * self.level;
                if has_tone {
                    let turn = &mut self.turns[side];
                    *turn = (*turn + steps[side]).fract();
                    let wave = (*turn * TAU).sin()
                        + 0.5 * (*turn * 2.0 * TAU).sin()
                        + 0.33 * (*turn * 3.0 * TAU).sin();
                    *sample += wave * self.tone_level;
                }
            }
        }
        if self.fall > 0.0 {
            self.at -= self.fall * out.len() as f32;
            if self.at <= 0.0 {
                (self.at, self.fall) = (0.0, 0.0);
            }
        }
    }
}

fn white(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// What hits on the first beat: a deep tone that sinks, a short crack, and a splash that rings on.
#[derive(Clone, Copy, Default)]
struct Impact {
    /// Frames until it begins, and since then. Nothing is heard of it when `level` is 0.
    wait: usize,
    at: usize,
    level: f32,
    /// Share of the deep tone.
    deep: f32,
    hertz: f32,
    turn: f32,
    low: Frame,
    seed: u32,
}

impl Impact {
    const LENGTH: usize = RATE as usize * 4;

    fn render(&mut self, out: &mut [Frame]) {
        if self.level == 0.0 {
            return;
        }
        let skipped = self.wait.min(out.len());
        self.wait -= skipped;
        let out = &mut out[skipped..];
        let t = self.at as f32 / RATE;
        let boom = 0.34 * (-t / 0.42).exp() * self.deep;
        let splash = 0.13 * (-t / 0.8).exp();
        let crack = 0.3 * (-t / 0.012).exp();
        let end = (Self::LENGTH - self.at) as f32 / RATE;
        let gain = self.level * end.min(1.0);
        let step = self.hertz * (1.0 + 1.6 * (-t / 0.05).exp()) / RATE;
        for (n, frame) in out.iter_mut().enumerate() {
            let rise = ((self.at + n) as f32 / 24.0).min(1.0);
            self.turn = (self.turn + step).fract();
            let tone = (self.turn * TAU).sin() * boom;
            for (side, sample) in frame.iter_mut().enumerate() {
                let white = white(&mut self.seed);
                self.low[side] += (white - self.low[side]) * 0.32;
                let high = white - self.low[side];
                *sample += (tone + high * splash + white * crack) * gain * rise;
            }
        }
        self.at += out.len();
        if self.at + out.len() >= Self::LENGTH {
            self.level = 0.0;
        }
    }
}

/// One stroke of something short.
struct Stroke {
    sound: Arc<[Frame]>,
    at: f64,
    /// How fast it is played, which also makes it higher.
    speed: f64,
    gain: f32,
    /// Frames until it is heard.
    wait: usize,
}

const STROKES: usize = 16;

pub struct Extras {
    pub riser: Riser,
    fall: Riser,
    impacts: [Impact; 2],
    strokes: [Option<Stroke>; STROKES],
    /// Taken when a song has none of its own.
    snare: Arc<[Frame]>,
    hat: Arc<[Frame]>,
    heart: Arc<[Frame]>,
    seed: u32,
    /// Tests want to hear only the songs.
    #[cfg(test)]
    pub is_muted: bool,
}

impl Extras {
    pub fn new() -> Self {
        Self {
            riser: Riser::new(),
            fall: Riser::new(),
            impacts: [Impact::default(); 2],
            strokes: Default::default(),
            snare: snare(),
            hat: hat(),
            heart: heart(),
            seed: 0x51f1_5eed,
            #[cfg(test)]
            is_muted: false,
        }
    }

    pub fn is_silent(&self) -> bool {
        self.riser.is_silent()
            && self.fall.is_silent()
            && self.impacts.iter().all(|impact| impact.level == 0.0)
            && self.strokes.iter().all(Option::is_none)
    }

    /// The big one of a drop or of a new song. `deep` is how much of it is felt rather than heard,
    /// and `hertz` a note that goes with the song.
    pub fn impact(&mut self, level: f32, deep: f32, hertz: f32, wait: usize) {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(12_345);
        // The older one has rung the longest.
        let oldest = self
            .impacts
            .iter_mut()
            .max_by_key(|impact| (impact.level == 0.0, impact.at));
        if let Some(slot) = oldest {
            *slot = Impact {
                level,
                deep,
                hertz,
                wait,
                seed: self.seed | 1,
                ..Impact::default()
            };
        }
    }

    pub fn fall(&mut self, level: f32, seconds: f64) {
        self.fall.drop_from(level, seconds as f32);
    }

    /// `own` is the snare of the song.
    pub fn snare(&mut self, own: Option<&Arc<[Frame]>>, gain: f32, speed: f64, wait: usize) {
        let sound = own.unwrap_or(&self.snare).clone();
        self.stroke(sound, gain, speed, wait);
    }

    pub fn hat(&mut self, gain: f32, wait: usize) {
        self.stroke(self.hat.clone(), gain, 1.0, wait);
    }

    /// One of the two thumps of a heart.
    pub fn heart(&mut self, gain: f32, speed: f64, wait: usize) {
        self.stroke(self.heart.clone(), gain, speed, wait);
    }

    fn stroke(&mut self, sound: Arc<[Frame]>, gain: f32, speed: f64, wait: usize) {
        let free = self.strokes.iter_mut().find(|slot| slot.is_none());
        if let Some(slot) = free {
            *slot = Some(Stroke {
                sound,
                at: 0.0,
                speed,
                gain,
                wait,
            });
        }
    }

    pub fn render(&mut self, out: &mut [Frame], bin: &mut Bin) {
        #[cfg(test)]
        if self.is_muted {
            return;
        }
        self.riser.render(out);
        self.fall.render(out);
        for impact in &mut self.impacts {
            impact.render(out);
        }
        for slot in &mut self.strokes {
            if slot.as_mut().is_none_or(|stroke| stroke.render(out)) {
                continue;
            }
            if let Some(stroke) = slot.take() {
                if Arc::strong_count(&stroke.sound) == 1 {
                    bin.put(Waste::Sound(stroke.sound));
                }
            }
        }
    }
}

impl Stroke {
    /// False when it is over.
    fn render(&mut self, out: &mut [Frame]) -> bool {
        let skipped = self.wait.min(out.len());
        self.wait -= skipped;
        for frame in &mut out[skipped..] {
            let index = self.at as usize;
            let Some([a, b]) = self.sound.get(index..index + 2) else {
                return false;
            };
            let t = (self.at - index as f64) as f32;
            for (side, sample) in frame.iter_mut().enumerate() {
                *sample += (a[side] + (b[side] - a[side]) * t) * self.gain;
            }
            self.at += self.speed;
        }
        true
    }
}

fn snare() -> Arc<[Frame]> {
    let mut seed = 0x1234_5677;
    let mut low = [0.0f32; 2];
    let sound = (0..8000).map(|n| {
        let t = n as f32 / RATE;
        let body = (TAU * (185.0 * t + 6.0 * (1.0 - (-t / 0.012).exp()))).sin();
        let body = body * (-t / 0.045).exp() * 0.5;
        let end = (8000 - n) as f32 / 800.0;
        [0, 1].map(|side: usize| {
            let white = white(&mut seed);
            low[side] += (white - low[side]) * 0.12;
            let rattle = (white - low[side]) * (-t / 0.055).exp() * 0.42;
            (body + rattle) * (n as f32 / 24.0).min(1.0) * end.min(1.0) * 0.6
        })
    });
    sound.collect()
}

fn hat() -> Arc<[Frame]> {
    let mut seed = 0x7654_3211;
    let mut low = [0.0f32; 2];
    let sound = (0..5200).map(|n| {
        let t = n as f32 / RATE;
        let end = (5200 - n) as f32 / 800.0;
        [0, 1].map(|side: usize| {
            let white = white(&mut seed);
            low[side] += (white - low[side]) * 0.62;
            (white - low[side]) * (-t / 0.03).exp() * (n as f32 / 16.0).min(1.0) * end.min(1.0)
        })
    });
    sound.collect()
}

/// Deep and round, as it is heard from inside, with enough above it for small speakers.
fn heart() -> Arc<[Frame]> {
    const LENGTH: usize = 14_400;
    let mut turn = 0.0f32;
    let sound = (0..LENGTH).map(|n| {
        let t = n as f32 / RATE;
        turn = (turn + (46.0 + 44.0 * (-t / 0.03).exp()) / RATE).fract();
        let rise = (n as f32 / 160.0).min(1.0);
        let end = ((LENGTH - n) as f32 / 2400.0).min(1.0);
        let body = ((turn * TAU).sin() * 2.4 * (-t / 0.1).exp()).tanh();
        let knock = (t * 172.0 * TAU).sin() * (-t / 0.028).exp() * 0.3;
        [(body + knock) * rise * end * 0.27; 2]
    });
    sound.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(extras: &mut Extras, seconds: f32) -> Vec<Frame> {
        let mut bin = Bin::new();
        let mut all = vec![[0.0; 2]; (seconds * RATE) as usize / 128 * 128];
        for block in all.chunks_mut(128) {
            extras.render(block, &mut bin);
        }
        all
    }

    fn peak(audio: &[Frame]) -> f32 {
        audio
            .iter()
            .flatten()
            .fold(0.0, |peak, x| peak.max(x.abs()))
    }

    #[test]
    fn an_impact_hits_at_once_rings_on_and_ends() {
        let mut extras = Extras::new();
        extras.impact(1.0, 1.0, 45.0, 0);
        let audio = render(&mut extras, 5.0);
        assert!((0.3..0.9).contains(&peak(&audio[..960])));
        // A second later there is still something, and at the end nothing.
        assert!(peak(&audio[48_000..52_000]) > 0.02);
        assert!(extras.is_silent());
    }

    #[test]
    fn strokes_fall_where_they_should() {
        let mut extras = Extras::new();
        extras.snare(None, 1.0, 1.0, 1000);
        extras.hat(0.5, 9000);
        let audio = render(&mut extras, 1.0);
        assert_eq!(peak(&audio[..1000]), 0.0);
        assert!(peak(&audio[1000..1300]) > 0.2);
        assert!(peak(&audio[9010..9200]) > 0.1);
        assert!(extras.is_silent());
    }

    #[test]
    fn what_rises_gets_louder_and_what_falls_gets_quieter() {
        let mut extras = Extras::new();
        extras.riser.at = 0.4;
        extras.riser.tone = 1.0;
        let early = peak(&render(&mut extras, 0.5));
        extras.riser.at = 1.0;
        let late = peak(&render(&mut extras, 0.5));
        assert!(late > early * 2.0, "{early} {late}");
        extras.riser.at = 0.0;
        render(&mut extras, 1.0);
        extras.fall(0.7, 1.0);
        let audio = render(&mut extras, 2.0);
        assert!(peak(&audio[..9600]) > peak(&audio[38_400..48_000]) * 3.0);
        assert!(extras.is_silent());
    }
}
