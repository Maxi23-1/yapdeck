//! Goes through a song once and keeps what matters about it, in small steps. The sound itself is
//! never kept, so a mix of three hours needs a few dozen megabytes.

use crate::{
    filter::{ear, Biquad, Halver, Split},
    Frame, COLUMNS, RATE,
};
use realfft::{num_complex::Complex32, RealFftPlanner, RealToComplex};
use std::{f32::consts::PI, sync::Arc};

/// Steps in a second of nearly everything here.
pub const PACE: usize = 100;
/// Steps that share a row of [`Heard::colour`].
pub const ROW: usize = 2;
/// Pitch classes are kept this much finer than a semitone, until the tuning is known.
pub const FINE: usize = 5;
pub const PITCHES: usize = 12 * FINE;

const STEP: usize = RATE / PACE;
const HALF: f32 = RATE as f32 / 2.0;
const WINDOW: usize = 1024;
/// One reading of the song.
const CHUNK: usize = 48 * STEP;
/// Levels in [`Heard::colour`] are this many to one.
pub const SHADES: f32 = 30.0;

/// How sudden the sound rises, in four ranges of frequency.
#[derive(Default)]
pub struct Rise {
    /// Kick drum and bass.
    pub low: Vec<f32>,
    /// Snare drum, voice and most notes.
    pub middle: Vec<f32>,
    /// Cymbals.
    pub high: Vec<f32>,
    pub all: Vec<f32>,
}

pub struct Heard {
    pub duration: f64,
    pub rise: Rise,
    /// Rows of levels, one for each of `bands`.
    pub colour: Vec<u8>,
    /// Middle frequency of each band.
    pub bands: Vec<f32>,
    /// Loudness as power, both channels together.
    pub power: Vec<f32>,
    /// Power of what is in the middle and at the sides, where voices are.
    pub middle: Vec<f32>,
    pub side: Vec<f32>,
    /// From 0 for a tone to 1 for hiss, in the same range.
    pub hiss: Vec<f32>,
    /// Rows of [`PITCHES`], each of them the notes around a moment.
    pub notes: Vec<f32>,
    /// Seconds between those rows.
    pub notes_step: f64,
    /// Strength and direction of how far the notes are from 440 Hz.
    pub tuning: Complex32,
    pub peak: f32,
    /// Highest levels of three bands in each column of the wave.
    pub wave: Vec<[f32; 3]>,
}

impl Heard {
    /// Mean level of each band between two moments, in [`SHADES`].
    pub fn colour_between(&self, from: f64, to: f64) -> Vec<f32> {
        let mut levels = vec![0.0f32; self.bands.len()];
        let rows = between(
            from,
            to,
            ROW as f64 / PACE as f64,
            self.colour.len() / self.bands.len(),
        );
        let count = rows.len().max(1) as f32;
        for row in rows {
            let row = &self.colour[row * self.bands.len()..][..self.bands.len()];
            levels
                .iter_mut()
                .zip(row)
                .for_each(|(sum, x)| *sum += f32::from(*x) / count);
        }
        levels
    }
}

/// The steps between two moments, at least one if there are any.
pub fn between(from: f64, to: f64, step: f64, count: usize) -> std::ops::Range<usize> {
    let first = ((from / step).round().max(0.0) as usize).min(count.saturating_sub(1));
    let last = ((to / step).round().max(0.0) as usize).clamp((first + 1).min(count), count);
    first..last
}

/// Frames that are looked at together to hear notes, at a quarter of the rate.
#[derive(Clone, Copy)]
pub struct Look {
    pub window: usize,
    pub step: usize,
}

impl Look {
    /// For the key.
    pub const LONG: Self = Self {
        window: 8192,
        step: 2048,
    };
    /// For what happens in single beats.
    pub const SHORT: Self = Self {
        window: 4096,
        step: 1024,
    };
}

struct Transform {
    size: usize,
    window: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
    input: Vec<f32>,
    output: Vec<Complex32>,
    scratch: Vec<Complex32>,
    sizes: Vec<f32>,
}

impl Transform {
    /// A full-scale tone comes out as about 1.
    fn new(size: usize, blackman: bool) -> Self {
        let mut window: Vec<f32> = (0..size)
            .map(|n| {
                let turn = 2.0 * PI * n as f32 / size as f32;
                if blackman {
                    0.42 - 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos()
                } else {
                    0.5 - 0.5 * turn.cos()
                }
            })
            .collect();
        let scale = 2.0 / window.iter().sum::<f32>();
        window.iter_mut().for_each(|w| *w *= scale);
        let fft = RealFftPlanner::new().plan_fft_forward(size);
        Self {
            size,
            window,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            sizes: vec![0.0; size / 2 + 1],
            fft,
        }
    }

    fn sizes(&mut self, samples: &[f32]) -> &[f32] {
        for ((slot, x), w) in self.input.iter_mut().zip(samples).zip(&self.window) {
            *slot = x * w;
        }
        // It only fails with buffers of a wrong size.
        let _ = self
            .fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch);
        for (size, bin) in self.sizes.iter_mut().zip(&self.output) {
            *size = bin.norm_sqr().sqrt();
        }
        &self.sizes
    }
}

/// Triangular filters, six in an octave.
struct Bank {
    filters: Vec<(usize, Vec<f32>)>,
    middles: Vec<f32>,
}

impl Bank {
    fn new() -> Self {
        let bin = HALF / WINDOW as f32;
        let edge = |n: i32| 30.0 * 2f32.powf(n as f32 / 6.0);
        let count = (6.0 * (10_500.0f32 / 30.0).log2()) as i32;
        let (mut filters, mut middles) = (Vec::new(), Vec::<f32>::new());
        for n in 0..=count {
            let (from, middle, to) = (edge(n - 1), edge(n), edge(n + 1));
            let first = (from / bin).ceil() as usize;
            let mut weights: Vec<f32> = (first..=(to / bin) as usize)
                .map(|k| {
                    let at = k as f32 * bin;
                    ((at - from) / (middle - from))
                        .min((to - at) / (to - middle))
                        .max(0.0)
                })
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 {
                weights.iter_mut().for_each(|w| *w /= sum);
                let centre = weights
                    .iter()
                    .enumerate()
                    .map(|(k, w)| (first + k) as f32 * w);
                middles.push(centre.sum::<f32>() * bin);
                filters.push((first, weights));
            } else {
                let nearest = (middle / bin).round();
                if middles
                    .last()
                    .is_none_or(|last| (last - nearest * bin).abs() > 1e-3)
                {
                    middles.push(nearest * bin);
                    filters.push((nearest as usize, vec![1.0]));
                }
            }
        }
        Self { filters, middles }
    }

    fn fill(&self, sizes: &[f32], levels: &mut [f32]) {
        for (level, (first, weights)) in levels.iter_mut().zip(&self.filters) {
            *level = sizes[*first..]
                .iter()
                .zip(weights)
                .map(|(x, w)| x * w)
                .sum();
        }
    }
}

/// The loudest band of a loud moment, from looks here and there. Everything is measured against it.
fn reference(frames: i64, bank: &Bank, read: &impl Fn(i64, &mut [Frame])) -> f32 {
    const LOOKS: i64 = 400;
    // Twice the window at twice the rate has the same bins.
    let mut transform = Transform::new(2 * WINDOW, false);
    let mut buffer = vec![[0.0; 2]; 2 * WINDOW];
    let mut mono = vec![0.0; 2 * WINDOW];
    let mut levels = vec![0.0; bank.filters.len()];
    let mut loudest: Vec<f32> = (0..LOOKS)
        .map(|n| {
            read(frames * n / LOOKS, &mut buffer);
            for (x, [left, right]) in mono.iter_mut().zip(&buffer) {
                *x = (left + right) / 2.0;
            }
            bank.fill(transform.sizes(&mono), &mut levels);
            levels.iter().copied().fold(0.0, f32::max)
        })
        .collect();
    loudest.sort_by(f32::total_cmp);
    // Hiss alone is not made loud.
    loudest[LOOKS as usize * 95 / 100].max(1e-4)
}

/// Turns the bins of a spectrum into pitch classes.
struct Notes {
    look: Look,
    transform: Transform,
    /// For each bin that counts: the class below, how much goes to the one above, and its weight.
    places: Vec<(usize, f32, f32)>,
    first: usize,
    sums: Vec<f32>,
}

impl Notes {
    const RATE: f32 = RATE as f32 / 4.0;
    const LOW: f32 = 50.0;
    const HIGH: f32 = 2000.0;

    fn new(look: Look) -> Self {
        let bin = Self::RATE / look.window as f32;
        let first = (Self::LOW / bin).ceil() as usize;
        let last = (Self::HIGH / bin) as usize;
        let places = (first..=last)
            .map(|k| {
                let hertz = k as f32 * bin;
                let place = (12.0 * (hertz / 440.0).log2() + 69.0) * FINE as f32;
                let fade = |octaves: f32| (octaves * 2.0).clamp(0.0, 1.0);
                let ends = fade((hertz / Self::LOW).log2()) * fade((Self::HIGH / hertz).log2());
                let class = place.floor() as usize % PITCHES;
                (class, place.fract(), ends / hertz.sqrt())
            })
            .collect();
        Self {
            look,
            transform: Transform::new(look.window, true),
            places,
            first,
            sums: vec![0.0; look.window / 2 + 2],
        }
    }

    fn hear(&mut self, samples: &[f32], tuning: &mut Complex32, rows: &mut Vec<f32>) {
        let sizes = self.transform.sizes(samples);
        let mut sum = 0.0;
        for (slot, size) in self.sums[1..].iter_mut().zip(sizes) {
            sum += size;
            *slot = sum;
        }
        let loudest = sizes.iter().copied().fold(0.0, f32::max);
        let mut row = [0.0f32; PITCHES];
        if loudest > 1e-5 {
            for (n, (class, above, weight)) in self.places.iter().enumerate() {
                let k = self.first + n;
                // Against what is around it, so that every note counts and not just the bass.
                let from = (k as f32 / 1.41) as usize;
                let to = (((k as f32) * 1.41) as usize + 2).min(sizes.len());
                let around = (self.sums[to] - self.sums[from]) / (to - from) as f32;
                let value = sizes[k] / (around + 1e-3 * loudest) * weight;
                row[*class] += value * (1.0 - above);
                row[(class + 1) % PITCHES] += value * above;

                let (a, b, c) = (sizes[k - 1], sizes[k], sizes[k + 1]);
                if b > a && b >= c && b > 0.05 * loudest {
                    let (a, b, c) = (a.max(1e-9).ln(), b.ln(), c.max(1e-9).ln());
                    let off = 0.5 * (a - c) / (a - 2.0 * b + c - 1e-9);
                    let hertz = (k as f32 + off) * Self::RATE / self.look.window as f32;
                    if hertz > 100.0 {
                        let turn = 12.0 * (hertz / 440.0).log2();
                        *tuning += Complex32::from_polar(sizes[k], 2.0 * PI * turn);
                    }
                }
            }
        }
        rows.extend_from_slice(&row);
    }
}

/// Gives the frames of a stream that begin `step` apart and are centred on their time.
struct Slices {
    samples: Vec<f32>,
    size: usize,
    step: usize,
}

impl Slices {
    fn new(size: usize, step: usize) -> Self {
        Self {
            samples: vec![0.0; size / 2],
            size,
            step,
        }
    }

    fn each(&mut self, mut take: impl FnMut(&[f32])) {
        let mut at = 0;
        while at + self.size <= self.samples.len() {
            take(&self.samples[at..at + self.size]);
            at += self.step;
        }
        self.samples.drain(..at.min(self.samples.len()));
    }
}

pub fn hear(frames: i64, look: Look, read: &impl Fn(i64, &mut [Frame])) -> Heard {
    let frames = frames.max(0);
    let bank = Bank::new();
    let loud = reference(frames, &bank, read);
    let steps = (frames as usize).div_ceil(STEP);
    let bands = bank.middles.len();
    let ranges = [
        0..bank.middles.partition_point(|hertz| *hertz < 160.0),
        bank.middles.partition_point(|hertz| *hertz < 160.0)
            ..bank.middles.partition_point(|hertz| *hertz < 2000.0),
        bank.middles.partition_point(|hertz| *hertz < 2000.0)..bands,
    ];

    let mut heard = Heard {
        duration: frames as f64 / RATE as f64,
        rise: Rise::default(),
        colour: Vec::with_capacity(steps / ROW * bands),
        bands: bank.middles.clone(),
        power: Vec::with_capacity(steps),
        middle: Vec::with_capacity(steps),
        side: Vec::with_capacity(steps),
        hiss: Vec::with_capacity(steps),
        notes: Vec::new(),
        notes_step: (4 * look.step) as f64 / RATE as f64,
        tuning: Complex32::default(),
        peak: 0.0,
        wave: Vec::with_capacity(frames as usize * COLUMNS / RATE + 1),
    };

    let mut ears = [ear(), ear()];
    let mut split = Split::new(RATE as f32, 200.0, 2000.0);
    let voice = || [Biquad::high(HALF, 300.0), Biquad::low(HALF, 3400.0)];
    let mut voices = [voice(), voice()];
    let (mut halve_middle, mut halve_side, mut quarter) =
        (Halver::new(), Halver::new(), Halver::new());
    let mut notes = Notes::new(look);
    let mut transform = Transform::new(WINDOW, false);
    let mut slices = Slices::new(WINDOW, STEP / 2);
    let mut long_slices = Slices::new(look.window, look.step);

    let mut buffer = vec![[0.0; 2]; CHUNK];
    let (mut middle, mut side) = (vec![0.0; CHUNK], vec![0.0; CHUNK]);
    let mut half_side = Vec::new();
    let mut column = ([0.0f32; 3], 0);
    let mut levels = vec![0.0; bands];
    // The two steps before, for the rise, and the row of colours that is being added up.
    let mut past = [vec![0.0; bands], vec![0.0; bands]];
    let mut row = (vec![0.0; bands], 0);
    // Powers of the voice range are counted on their own, because they come a little later.
    let mut voiced = [(0.0, 0), (0.0, 0)];

    let mut at = 0;
    // The last looks reach past the end.
    let end = frames + (2 * look.window + CHUNK) as i64;
    while at < end {
        read(at, &mut buffer);
        for (n, step) in buffer.chunks(STEP).enumerate() {
            if at + (n * STEP) as i64 >= frames {
                break;
            }
            let mut power = 0.0;
            for frame in step {
                heard.peak = heard.peak.max(frame[0].abs()).max(frame[1].abs());
                for (x, ear) in frame.iter().zip(&mut ears) {
                    let y = ear[0].next(*x);
                    power += ear[1].next(y).powi(2);
                }
            }
            heard.power.push(power / STEP as f32);
        }
        for ((m, s), [left, right]) in middle.iter_mut().zip(&mut side).zip(&buffer) {
            *m = (left + right) / 2.0;
            *s = (left - right) / 2.0;
        }
        for x in &middle {
            for (peak, y) in column.0.iter_mut().zip(split.next(*x)) {
                *peak = peak.max(y.abs());
            }
            column.1 += 1;
            if column.1 == RATE / COLUMNS {
                heard.wave.push(column.0);
                column = Default::default();
            }
        }

        let before = slices.samples.len();
        halve_middle.push(&middle, &mut slices.samples);
        quarter.push(&slices.samples[before..], &mut long_slices.samples);
        half_side.clear();
        halve_side.push(&side, &mut half_side);
        let parts = [&slices.samples[before..], &half_side[..]];
        let sinks = [&mut heard.middle, &mut heard.side];
        for (((samples, sink), filters), sum) in parts
            .into_iter()
            .zip(sinks)
            .zip(&mut voices)
            .zip(&mut voiced)
        {
            for x in samples {
                let y = filters[0].next(*x);
                sum.0 += filters[1].next(y).powi(2);
                sum.1 += 1;
                if sum.1 == STEP / 2 {
                    sink.push(sum.0 / sum.1 as f32);
                    *sum = (0.0, 0);
                }
            }
        }

        slices.each(|samples| {
            let sizes = transform.sizes(samples);
            heard.hiss.push(flatness(sizes));
            bank.fill(sizes, &mut levels);
            for level in &mut levels {
                *level = (1.0 + 1000.0 * *level / loud).ln();
            }
            let rise = |b: usize| {
                let around = &past[0][b.saturating_sub(1)..(b + 2).min(bands)];
                (levels[b] - around.iter().copied().fold(0.0, f32::max)).max(0.0)
            };
            let sums = ranges.clone().map(|range| range.map(rise).sum::<f32>());
            let counts = ranges.clone().map(|range| range.len().max(1) as f32);
            heard.rise.low.push(sums[0] / counts[0]);
            heard.rise.middle.push(sums[1] / counts[1]);
            heard.rise.high.push(sums[2] / counts[2]);
            heard.rise.all.push(sums.iter().sum::<f32>() / bands as f32);
            past.swap(0, 1);
            past[1].copy_from_slice(&levels);

            row.0
                .iter_mut()
                .zip(&levels)
                .for_each(|(sum, level)| *sum += level);
            row.1 += 1;
            if row.1 == ROW {
                let shade = |sum: &mut f32| (std::mem::take(sum) / ROW as f32 * SHADES) as u8;
                heard.colour.extend(row.0.iter_mut().map(shade));
                row.1 = 0;
            }
        });
        long_slices.each(|samples| notes.hear(samples, &mut heard.tuning, &mut heard.notes));
        at += CHUNK as i64;
    }

    if column.1 > 0 {
        heard.wave.push(column.0);
    }
    heard
        .wave
        .truncate((frames as usize * COLUMNS).div_ceil(RATE));
    let rise = &mut heard.rise;
    // Nothing rises at the very start, there was just nothing before.
    for curve in [
        &mut rise.low,
        &mut rise.middle,
        &mut rise.high,
        &mut rise.all,
    ] {
        curve.truncate(steps);
        curve.iter_mut().take(2).for_each(|x| *x = 0.0);
    }
    for curve in [&mut heard.middle, &mut heard.side, &mut heard.hiss] {
        curve.truncate(steps);
    }
    heard.colour.truncate(steps / ROW * bands);
    let rows = (heard.duration / heard.notes_step).ceil() as usize;
    heard.notes.truncate(rows * PITCHES);
    heard
}

/// How much the range of voices is like hiss.
fn flatness(sizes: &[f32]) -> f32 {
    let bin = HALF / WINDOW as f32;
    let range = &sizes[(300.0 / bin) as usize..(3400.0 / bin) as usize];
    let count = range.len() as f32;
    let mean: f32 = range.iter().map(|x| x * x).sum::<f32>() / count + 1e-12;
    let logs: f32 = range.iter().map(|x| (x * x + 1e-12).ln()).sum::<f32>() / count;
    (logs.exp() / mean).min(1.0)
}
