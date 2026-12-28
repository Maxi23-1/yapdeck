//! Changes the speed of sound without changing its pitch, and the other way round.
//!
//! [`Stretch`] works on a stream, for music that plays. [`warp`] does a whole piece at once and
//! follows a map from moments of the source to moments of the result, so that every beat lands
//! exactly where it should.

mod attack;
mod formant;
mod pace;
mod tape;
mod vocoder;

pub use pace::Pace;

use attack::Attacks;
use tape::{Reader, Tape};
use vocoder::{Vocoder, OVERLAP};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rate: f32,
    /// Frames that are looked at together, a multiple of eight.
    pub block: usize,
}

impl Shape {
    /// Crisp drums and little to wait for when the speed changes.
    pub fn live(rate: f32) -> Self {
        Self::of(rate, 0.064)
    }

    /// Smoother notes and slightly softer drums.
    pub fn fine(rate: f32) -> Self {
        Self::of(rate, 0.0854)
    }

    fn of(rate: f32, seconds: f32) -> Self {
        Self {
            rate,
            block: (rate * seconds / 64.0).round() as usize * 64,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pitch {
    /// Up to an octave up or down.
    pub semitones: f32,
    /// Keeps the size of a voice, so that it does not turn into a chipmunk.
    pub keep_formants: bool,
}

/// Samples go in and out interleaved. It gets no memory after it was made.
pub struct Stretch {
    channels: usize,
    /// Frames between two grains.
    hop: usize,
    latency: (usize, usize),
    tape: Tape,
    attacks: Attacks,
    vocoder: Vocoder,
    /// Middle of the last grain, before it was moved for an attack.
    last: f64,
    /// Frames of the last step that already went out.
    taken: usize,
}

impl Stretch {
    pub fn new(channels: usize, shape: Shape) -> Self {
        let block = shape.block;
        assert!(channels > 0 && block >= 64 && block.is_multiple_of(2 * OVERLAP));
        let half = (block / 2) as f64 * Reader::MOST;
        let ahead = half as usize + Reader::REACH + Attacks::reach(shape.rate) + 1;
        Self {
            channels,
            hop: block / OVERLAP,
            latency: (ahead, block / 2),
            tape: Tape::new(channels, 2 * ahead + 8 * block),
            attacks: Attacks::new(shape.rate),
            vocoder: Vocoder::new(channels, block, shape.rate),
            last: 0.0,
            taken: block / OVERLAP,
        }
    }

    /// Frames it needs to know ahead of what it makes, and frames it keeps back after making them.
    /// What comes out now was decided by the speed of `latency().1` frames ago.
    pub fn latency(&self) -> (usize, usize) {
        self.latency
    }

    pub fn set_pitch(&mut self, pitch: Pitch) {
        let ratio = 2f64.powf(f64::from(pitch.semitones) / 12.0);
        self.vocoder.reader.set_ratio(ratio);
        self.vocoder.keep_formants = pitch.keep_formants;
    }

    /// How many frames [`Self::start`] wants from the place where it starts on.
    pub fn lead(&self, speed: f64) -> usize {
        (self.latency.0 as f64 + speed * self.latency.1 as f64).round() as usize
    }

    /// How many frames [`Self::start`] wants from before that place. With them it is in full swing
    /// from the first moment, and does not have to fade in.
    pub fn past(&self, speed: f64) -> usize {
        // As far as it looks ahead, a step more to compare with, and where the first grain is.
        self.latency.0 + (self.hop as f64 * (Reader::MOST + speed)).ceil() as usize
    }

    /// Forgets what came before. `input` is [`Self::past`] and then [`Self::lead`]. The next frame
    /// that comes out is the one between the two, and what goes in next is what follows `input`.
    pub fn start(&mut self, input: &[f32], speed: f64) {
        let past = self.past(speed);
        assert_eq!(input.len() / self.channels, past + self.lead(speed));
        self.tape.clear();
        self.attacks.clear();
        self.vocoder.clear();
        self.feed(input);
        // The grains that began earlier but reach into what comes out first.
        let middle = |n: usize| {
            let from = n as f64 * self.hop as f64 - self.latency.1 as f64;
            past as f64 + from * speed
        };
        let middles: [f64; OVERLAP - 1] = std::array::from_fn(|n| middle(n + 1));
        self.last = middle(0);
        middles.into_iter().for_each(|middle| self.step(middle));
        self.taken = self.hop;
    }

    /// The speed is the length of `input` against that of `output`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let frames = output.len() / self.channels;
        let speed = (input.len() / self.channels) as f64 / frames.max(1) as f64;
        let before = self.tape.fed as f64;
        let (mut done, mut fed) = (0, 0);
        while done < frames {
            if self.taken == self.hop {
                let now = done as f64 * speed;
                let next = now as usize * self.channels;
                self.feed(&input[fed..next]);
                fed = next;
                self.step(before + now - self.latency.0 as f64);
                self.taken = 0;
            }
            let count = (self.hop - self.taken).min(frames - done);
            let out = &mut output[done * self.channels..(done + count) * self.channels];
            for channel in 0..self.channels {
                let made = self.vocoder.made(channel).skip(self.taken);
                let slots = out[channel..].iter_mut().step_by(self.channels);
                slots.zip(made).for_each(|(slot, x)| *slot = x);
            }
            self.taken += count;
            done += count;
        }
        self.feed(&input[fed..]);
    }

    fn feed(&mut self, input: &[f32]) {
        self.tape.push(input);
        self.attacks.push(input, self.channels);
    }

    fn step(&mut self, middle: f64) {
        let speed = (middle - self.last) / self.hop as f64;
        self.last = middle;
        let (at, attack) = self.attacks.hold(middle, speed, self.hop as f64);
        self.vocoder.step(&self.tape, at.round() as i64, attack);
    }
}

/// A moment of the source and the moment of the result it belongs to, in frames.
pub type Knot = (f64, f64);

/// Where in the source the frame `to` of the result comes from. The line goes on at both ends.
fn source_of(map: &[Knot], to: f64) -> f64 {
    let next = map
        .partition_point(|knot| knot.1 <= to)
        .clamp(1, map.len() - 1);
    let (a, b) = (map[next - 1], map[next]);
    a.0 + (to - a.1) * (b.0 - a.0) / (b.1 - a.1)
}

/// Makes the part of the result between the first and the last knot. Both sides of the knots must
/// go up. All channels are treated as one, so stems that are warped together still add up.
///
/// Before the start and after the end of `input` there is silence.
pub fn warp(input: &[f32], channels: usize, map: &[Knot], pitch: Pitch, shape: Shape) -> Vec<f32> {
    warp_while(input, channels, map, pitch, shape, |_| true).unwrap_or_default()
}

/// Like [`warp`], but gives up as soon as `go_on`, which gets the share that is done, says no.
pub fn warp_while(
    input: &[f32],
    channels: usize,
    map: &[Knot],
    pitch: Pitch,
    shape: Shape,
    mut go_on: impl FnMut(f32) -> bool,
) -> Option<Vec<f32>> {
    /// Pieces between two questions, about a tenth of a second.
    const ASK: usize = 20;
    let goes_up = |pair: &[Knot]| pair[1].0 > pair[0].0 && pair[1].1 > pair[0].1;
    assert!(map.len() >= 2 && map.windows(2).all(goes_up));
    let start = map[0].1;
    let length = (map[map.len() - 1].1 - start).round() as usize;
    let mut stretch = Stretch::new(channels, shape);
    stretch.set_pitch(pitch);

    let read = |from: i64, to: i64, into: &mut Vec<f32>| {
        into.clear();
        into.resize((to - from).max(0) as usize * channels, 0.0);
        let frames = (input.len() / channels) as i64;
        let (first, last) = (from.clamp(0, frames), to.clamp(0, frames));
        if first < last {
            let at = (first - from) as usize * channels;
            let piece = &input[first as usize * channels..last as usize * channels];
            into[at..at + piece.len()].copy_from_slice(piece);
        }
    };
    // What has to be known before frame `n` can come out.
    let (ahead, behind) = stretch.latency();
    let needed = |n: usize| {
        let at = source_of(map, start + (n + behind) as f64);
        at.round() as i64 + ahead as i64
    };

    let mut piece = Vec::new();
    let mut fed = needed(0);
    let speed = (map[1].0 - map[0].0) / (map[1].1 - map[0].1);
    let first = fed - (stretch.past(speed) + stretch.lead(speed)) as i64;
    read(first, fed, &mut piece);
    stretch.start(&piece, speed);

    let mut output = vec![0.0; length * channels];
    let mut done = 0;
    for (n, out) in output.chunks_mut(256 * channels).enumerate() {
        if n % ASK == 0 && !go_on(done as f32 / length as f32) {
            return None;
        }
        done += out.len() / channels;
        let next = needed(done).max(fed);
        read(fed, next, &mut piece);
        stretch.process(&piece, out);
        fed = next;
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(hertz: f32, seconds: f32) -> Vec<f32> {
        let step = std::f32::consts::TAU * hertz / RATE;
        (0..(seconds * RATE) as usize)
            .flat_map(|n| [(n as f32 * step).sin() * 0.5; 2])
            .collect()
    }

    fn crossings(samples: &[f32]) -> f32 {
        let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
        let count = left
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        count as f32 * RATE / left.len() as f32
    }

    #[test]
    fn tempo_and_pitch_are_apart() {
        let input = sine(440.0, 2.0);
        let map = [(0.0, 0.0), (96_000.0, 76_800.0)];
        let faster = warp(&input, 2, &map, Pitch::default(), Shape::fine(RATE));
        assert_eq!(faster.len(), 76_800 * 2);
        assert!((crossings(&faster[9600..140_000]) - 440.0).abs() < 4.0);

        let pitch = Pitch {
            semitones: 12.0,
            keep_formants: false,
        };
        let map = [(0.0, 0.0), (96_000.0, 96_000.0)];
        let higher = warp(&input, 2, &map, pitch, Shape::fine(RATE));
        assert!((crossings(&higher[9600..180_000]) - 880.0).abs() < 8.0);
    }

    /// Clicks at uneven beats have to come out exactly on an even grid.
    #[test]
    fn beats_land_where_the_map_says() {
        let beats: Vec<f64> = (0..9)
            .map(|n| n as f64 * 24_000.0 + [0.0, 900.0, -700.0][n % 3])
            .collect();
        let mut input = vec![0.0f32; 230_000 * 2];
        for at in &beats {
            for n in 0..200 {
                let sample = (1.0 - n as f32 / 200.0) * if n % 8 < 4 { 0.8 } else { -0.8 };
                input[(*at as usize + n) * 2..][..2].fill(sample);
            }
        }
        let map: Vec<Knot> = beats
            .iter()
            .enumerate()
            .map(|(n, at)| (*at, n as f64 * 22_000.0))
            .collect();
        let output = warp(&input, 2, &map, Pitch::default(), Shape::fine(RATE));
        for (beat, at) in beats.iter().enumerate().take(8).skip(1) {
            // The middle of the energy near the beat, against that of the click itself.
            let centre = |samples: &[f32], at: usize| {
                let around = &samples[(at - 2400) * 2..(at + 2400) * 2];
                let (mut sum, mut all) = (0.0f64, 1e-12f64);
                for (n, frame) in around.chunks(2).enumerate() {
                    let energy = f64::from(frame[0]).powi(2);
                    sum += energy * n as f64;
                    all += energy;
                }
                sum / all - 2400.0
            };
            let wanted = centre(&input, *at as usize);
            let got = centre(&output, beat * 22_000);
            let off = (got - wanted) / 48.0;
            assert!(off.abs() < 6.0, "beat {beat} is {off:.1} ms off");
        }
    }

    #[test]
    fn a_stream_starts_exactly_where_it_is_told() {
        let input = sine(200.0, 2.0);
        for speed in [0.8f64, 1.0, 1.25] {
            let mut stretch = Stretch::new(2, Shape::live(RATE));
            let first = stretch.past(speed) + stretch.lead(speed);
            stretch.start(&input[..first * 2], speed);
            let mut output = vec![0.0; 128 * 2 * 100];
            let (mut fed, mut wanted) = (first, first as f64);
            for out in output.chunks_mut(256) {
                wanted += 128.0 * speed;
                stretch.process(&input[fed * 2..wanted as usize * 2], out);
                fed = wanted as usize;
            }
            assert!((crossings(&output) - 200.0).abs() < 6.0);
            let peak = output
                .iter()
                .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
            assert!((0.45..0.56).contains(&peak), "{speed}: {peak}");
            let bend = |w: &[f32]| (w[0] - 2.0 * w[2] + w[4]).abs();
            let sharpest = output.windows(5).map(bend).fold(0.0f32, f32::max);
            assert!(sharpest < 0.002, "{speed}: a click of {sharpest}");
        }
    }

    /// Prints how much of the time it needs. `cargo test -p yapdeck-stretch -- --nocapture`
    #[test]
    fn is_quick_enough_for_live_music() {
        let input = sine(330.0, 10.0);
        for (name, shape) in [("live", Shape::live(RATE)), ("fine", Shape::fine(RATE))] {
            let mut stretch = Stretch::new(2, shape);
            let mut out = [0.0; 256];
            let (mut worst, begin) = (0.0f64, std::time::Instant::now());
            for piece in input.as_chunks::<256>().0 {
                let one = std::time::Instant::now();
                stretch.process(piece, &mut out);
                worst = worst.max(one.elapsed().as_secs_f64());
            }
            let share = begin.elapsed().as_secs_f64() / 10.0;
            println!(
                "{name}: {:.2} % of a core, worst block {:.2} ms",
                share * 100.0,
                worst * 1e3
            );
            assert!(share < 0.5);
        }
    }

    fn noise(seed: u32) -> impl FnMut() -> f32 {
        let mut state = seed;
        move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 - 0.5
        }
    }

    #[test]
    fn stems_still_add_up() {
        let mut noise = noise(5);
        let voice = sine(311.0, 2.0);
        let drums = (0..voice.len()).map(|n| noise() * (-((n / 2 % 12_000) as f32) / 900.0).exp());
        let all: Vec<f32> = voice
            .iter()
            .zip(drums)
            .flat_map(|(a, b)| [*a, b, a + b])
            .collect();
        let map = [(0.0, 0.0), (48_000.0, 45_000.0), (96_000.0, 96_000.0)];
        let pitch = Pitch {
            semitones: -2.0,
            keep_formants: true,
        };
        let out = warp(&all, 6, &map, pitch, Shape::fine(RATE));
        for x in out.chunks(3) {
            assert!((x[0] + x[1] - x[2]).abs() < 1e-3, "{x:?}");
        }
    }

    #[test]
    fn the_same_speed_changes_nothing() {
        let mut noise = noise(9);
        let input: Vec<f32> = (0..96_000).map(|_| noise()).collect();
        let map = [(0.0, 0.0), (48_000.0, 48_000.0)];
        let out = warp(&input, 2, &map, Pitch::default(), Shape::live(RATE));
        let off = out
            .iter()
            .zip(&input)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(off < 1e-3, "{off}");
    }

    /// The bright part of a voice stays where it is.
    #[test]
    fn a_higher_voice_is_not_a_smaller_one() {
        // Pulses at 120 Hz that ring at 900 Hz.
        let input: Vec<f32> = (0..96_000)
            .flat_map(|n| {
                let t = (n % 400) as f32 / RATE;
                [(std::f32::consts::TAU * 900.0 * t).sin() * (-t * 500.0).exp() * 0.5; 2]
            })
            .collect();
        let map = [(0.0, 0.0), (96_000.0, 96_000.0)];
        let level = |samples: &[f32], hertz: f32| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, frame) in samples[40_000..136_000].chunks(2).enumerate() {
                let turn = std::f32::consts::TAU * hertz * n as f32 / RATE;
                re += frame[0] * turn.cos();
                im += frame[0] * turn.sin();
            }
            10.0 * (re * re + im * im + 1e-6).log10()
        };
        let ring = |keep_formants: bool| {
            let pitch = Pitch {
                semitones: 12.0,
                keep_formants,
            };
            let out = warp(&input, 2, &map, pitch, Shape::live(RATE));
            // Partials are at multiples of 240 Hz now.
            level(&out, 960.0) - level(&out, 1920.0)
        };
        let (moved, kept) = (ring(false), ring(true));
        assert!(moved < 0.0 && kept > 5.0, "{moved} {kept}");
    }

    #[test]
    fn gets_over_broken_sound() {
        let mut input = sine(330.0, 2.0);
        input[20_000..20_010].fill(f32::NAN);
        let map = [(0.0, 0.0), (90_000.0, 96_000.0)];
        let out = warp(&input, 2, &map, Pitch::default(), Shape::live(RATE));
        let level = out[100_000..]
            .iter()
            .fold(0.0f32, |most, x| most.max(x.abs()));
        assert!((0.4..0.7).contains(&level), "{level}");
    }
}
