//! Changes the speed of sound without changing its pitch, and the other way round.
//!
//! [`Stretch`] works on a stream, for music that plays. [`warp`] does a whole piece at once and
//! follows a map from moments of the source to moments of the result, so that every beat lands
//! exactly where it should. The work is done by signalsmith-stretch, see `vendor`.

use std::{ffi::c_int, ptr::NonNull};

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

extern "C" {
    fn yd_stretch_new(channels: c_int, block: c_int, interval: c_int, spread: bool) -> *mut Raw;
    fn yd_stretch_free(stretch: *mut Raw);
    fn yd_stretch_input_latency(stretch: *const Raw) -> c_int;
    fn yd_stretch_output_latency(stretch: *const Raw) -> c_int;
    fn yd_stretch_pitch(stretch: *mut Raw, semitones: f32, tonality: f32, keep_formants: bool);
    fn yd_stretch_start(
        stretch: *mut Raw,
        input: *const f32,
        known: c_int,
        run: c_int,
        output_frames: c_int,
    );
    fn yd_stretch_process(
        stretch: *mut Raw,
        input: *const f32,
        input_frames: c_int,
        output: *mut f32,
        output_frames: c_int,
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Frames that are looked at together, and how far apart those looks are.
    pub block: usize,
    pub interval: usize,
    /// Spreads the work evenly, for sound that is made while it plays.
    pub spread: bool,
}

impl Shape {
    pub fn live(rate: f32) -> Self {
        Self {
            spread: true,
            ..Self::fine(rate)
        }
    }

    pub fn fine(rate: f32) -> Self {
        Self {
            block: (rate * 0.12) as usize,
            interval: (rate * 0.03) as usize,
            spread: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pitch {
    pub semitones: f32,
    /// Keeps the size of a voice, so that it does not turn into a chipmunk.
    pub keep_formants: bool,
}

/// Samples go in and out interleaved.
pub struct Stretch {
    raw: NonNull<Raw>,
    channels: usize,
    shape: Shape,
    latency: (usize, usize),
}

// SAFETY: it owns everything it points to and shares nothing.
unsafe impl Send for Stretch {}

impl Stretch {
    pub fn new(channels: usize, shape: Shape) -> Self {
        assert!(channels > 0 && shape.interval > 0 && shape.block >= shape.interval);
        // SAFETY: the sizes are positive. Null is checked below.
        let raw = unsafe {
            yd_stretch_new(
                channels as c_int,
                shape.block as c_int,
                shape.interval as c_int,
                shape.spread,
            )
        };
        let raw = NonNull::new(raw).expect("no memory for a stretcher");
        // SAFETY: `raw` was just made.
        let latency = unsafe {
            (
                yd_stretch_input_latency(raw.as_ptr()) as usize,
                yd_stretch_output_latency(raw.as_ptr()) as usize,
            )
        };
        Self {
            raw,
            channels,
            shape,
            latency,
        }
    }

    /// Frames it needs to know ahead of what it makes, and frames it keeps back after making them.
    /// What comes out now was decided by the speed of `latency().1` frames ago.
    pub fn latency(&self) -> (usize, usize) {
        self.latency
    }

    pub fn set_pitch(&mut self, pitch: Pitch) {
        // Above this the harmonics are not moved, which keeps hiss and cymbals natural.
        const TONALITY: f32 = 8000.0 / 48_000.0;
        // SAFETY: `raw` lives as long as `self`.
        unsafe {
            yd_stretch_pitch(
                self.raw.as_ptr(),
                pitch.semitones,
                TONALITY,
                pitch.keep_formants,
            );
        }
    }

    /// How many frames [`Self::start`] wants from the place where it starts on.
    pub fn lead(&self, speed: f64) -> usize {
        (self.latency.0 as f64 + speed * self.latency.1 as f64).round() as usize
    }

    /// How many frames [`Self::start`] wants from before that place. With them it is in full swing
    /// from the first moment, and does not have to fade in.
    pub fn past(&self, speed: f64) -> usize {
        let before = (self.shape.block + self.shape.interval) as f64;
        (before + speed * self.latency.1 as f64) as usize + 1
    }

    /// Forgets what came before. `input` is [`Self::past`] and then [`Self::lead`]. The next frame
    /// that comes out is the one between the two, and what goes in next is what follows `input`.
    pub fn start(&mut self, input: &[f32], speed: f64) {
        let frames = input.len() / self.channels;
        assert_eq!(frames, self.past(speed) + self.lead(speed));
        let out = self.latency.1 * 2;
        let run = (speed * out as f64).round() as usize;
        // SAFETY: `input` holds that many frames, and it is only read.
        unsafe {
            yd_stretch_start(
                self.raw.as_ptr(),
                input.as_ptr(),
                (frames - run) as c_int,
                run as c_int,
                out as c_int,
            );
        }
    }

    /// The speed is the length of `input` against that of `output`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let (from, to) = (input.len() / self.channels, output.len() / self.channels);
        // SAFETY: both hold as many frames as is said, and `input` is only read.
        unsafe {
            yd_stretch_process(
                self.raw.as_ptr(),
                input.as_ptr(),
                from as c_int,
                output.as_mut_ptr(),
                to as c_int,
            );
        }
    }
}

impl Drop for Stretch {
    fn drop(&mut self) {
        // SAFETY: nobody uses it any more.
        unsafe { yd_stretch_free(self.raw.as_ptr()) }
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
    for out in output.chunks_mut(256 * channels) {
        done += out.len() / channels;
        let next = needed(done).max(fed);
        read(fed, next, &mut piece);
        stretch.process(&piece, out);
        fed = next;
    }
    output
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
        for beat in 1..8 {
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
            let wanted = centre(&input, beats[beat] as usize);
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

    /// Prints how much of the time it needs. `cargo test -p yapdeck-stretch --release -- --nocapture`
    #[test]
    fn is_quick_enough_for_live_music() {
        let input = sine(330.0, 10.0);
        for (name, shape) in [("live", Shape::live(RATE)), ("fine", Shape::fine(RATE))] {
            let mut stretch = Stretch::new(2, shape);
            let mut out = [0.0; 256];
            let (mut worst, begin) = (0.0f64, std::time::Instant::now());
            for piece in input.chunks_exact(256) {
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
}
