//! One-click repairs. They make a new recording out of a stretch of another one.

use crate::{frames, media::Writer, Frame, Pcm, RATE};
use realfft::{num_complex::Complex32, ComplexToReal, RealFftPlanner, RealToComplex};
use std::{io, sync::Arc};
use yapdeck_engine::{NoiseFilter, NoiseMode, NoiseSettings};

const READ: usize = 4800;

/// A stretch of a recording, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
}

impl Stretch {
    fn frames(self) -> usize {
        (frames(self.to) - frames(self.from)).max(0) as usize
    }
}

/// Keeps voices and drops everything else, with the same filters as the microphone.
pub fn keep_voice(
    pcm: &Pcm,
    stretch: Stretch,
    mode: NoiseMode,
    strength: f32,
    out: &mut Writer,
) -> io::Result<()> {
    let settings = NoiseSettings {
        mode: Some(mode),
        strength,
        quiet_pauses: false,
    };
    let mut filters = [NoiseFilter::new(mode)?, NoiseFilter::new(mode)?];
    // The filters need a while to get used to the noise, and answer a little late.
    let settling = frames(2.0);
    let skip = settling as usize + filters[0].latency();
    let total = stretch.frames() + skip;
    let mut audio = vec![[0.0; 2]; READ];
    let mut sides = [vec![0.0; READ], vec![0.0; READ]];
    let mut done = 0;
    let first = frames(stretch.from) - settling;
    while done < total {
        let count = READ.min(total - done);
        read_mirrored(pcm, first + done as i64, &mut audio[..count]);
        for (side, (filter, samples)) in filters.iter_mut().zip(&mut sides).enumerate() {
            for (sample, frame) in samples.iter_mut().zip(&audio[..count]) {
                *sample = frame[side];
            }
            filter.process(&mut samples[..count], &settings);
        }
        let from = skip.saturating_sub(done).min(count);
        let clean: Vec<Frame> = (from..count).map(|i| [sides[0][i], sides[1][i]]).collect();
        out.push(&clean)?;
        done += count;
    }
    Ok(())
}

/// What would come before the start is its own beginning backwards, which has the same noise.
fn read_mirrored(pcm: &Pcm, from: i64, out: &mut [Frame]) {
    pcm.read(from, out);
    let before = ((-from).max(0) as usize).min(out.len());
    if before > 0 {
        let mirrored = &mut out[..before];
        pcm.read(-from - before as i64, mirrored);
        mirrored.reverse();
    }
}

/// Takes steady noise out of anything: hum, hiss, a fan behind music. `sample` is a stretch with
/// nothing but the noise. Without one, the quietest moments are taken for it.
pub fn reduce_noise(
    pcm: &Pcm,
    stretch: Stretch,
    sample: Option<Stretch>,
    strength: f32,
    out: &mut Writer,
) -> io::Result<()> {
    const SIZE: usize = 2048;
    let profile = match sample.filter(|sample| sample.frames() > SIZE) {
        Some(sample) => noise_profile(pcm, sample, SIZE, |levels| {
            1.25 * levels.iter().sum::<f32>() / levels.len() as f32
        }),
        None => noise_profile(pcm, stretch, SIZE, |levels| {
            // Even in the quietest moments the noise is somewhat below its average.
            levels.sort_by(f32::total_cmp);
            1.7 * levels[levels.len() / 8]
        }),
    };
    let strength = strength.clamp(0.0, 1.0);
    let floor = 10f32.powf(-(4.0 + 32.0 * strength) / 20.0);
    let power: Vec<f32> = profile
        .iter()
        .map(|level| (level * (0.7 + 0.8 * strength)).powi(2).max(1e-12))
        .collect();
    let bins = SIZE / 2 + 1;
    let mut before = vec![1.0f32; bins];
    let mut gains = vec![1.0f32; bins];
    let mut smooth = vec![1.0f32; bins];
    process(pcm, stretch, SIZE, 4, out, |[left, right]| {
        // How far each bin stands out, remembering the frame before so that nothing flickers.
        for k in 0..bins {
            let loudest = left[k].norm_sqr().max(right[k].norm_sqr());
            let above = loudest / power[k];
            let likely = 0.94 * before[k] + 0.06 * (above - 1.0).max(0.0);
            let gain = likely / (1.0 + likely);
            before[k] = (gain * gain * above).min(1e6);
            gains[k] = gain.max(floor);
        }
        for k in 0..bins {
            let near = &gains[k.saturating_sub(2)..(k + 3).min(bins)];
            smooth[k] = near.iter().sum::<f32>() / near.len() as f32;
        }
        for (k, gain) in smooth.iter().enumerate() {
            left[k] *= *gain;
            right[k] *= *gain;
        }
    })
}

/// Typical level of the noise in each bin, as `typical` sees it.
fn noise_profile(
    pcm: &Pcm,
    stretch: Stretch,
    size: usize,
    typical: impl Fn(&mut [f32]) -> f32,
) -> Vec<f32> {
    /// Plenty to know a noise by.
    const MOST: usize = 500;
    let mut fourier = Fourier::new(size);
    let room = stretch.frames().saturating_sub(size);
    let count = (room / (size / 2) + 1).min(MOST);
    let mut levels = vec![Vec::with_capacity(count); size / 2 + 1];
    let mut audio = vec![[0.0; 2]; size];
    for i in 0..count {
        let at = room * i / count.max(1);
        pcm.read(frames(stretch.from) + at as i64, &mut audio);
        // Digital silence says nothing about the noise.
        if audio.iter().flatten().all(|x| x.abs() < 1e-6) {
            continue;
        }
        let [left, right] = fourier.forward(&audio);
        for ((levels, l), r) in levels.iter_mut().zip(left).zip(right) {
            levels.push(l.norm().max(r.norm()));
        }
    }
    let of = |levels: &mut Vec<f32>| {
        if levels.is_empty() {
            0.0
        } else {
            typical(levels)
        }
    };
    levels.iter_mut().map(of).collect()
}

/// What to keep of a song in stereo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Voice,
    Music,
}

/// Separates what sits in the middle of a stereo mix, where singers are, from the rest.
pub fn split_voice(
    pcm: &Pcm,
    stretch: Stretch,
    keep: Part,
    strength: f32,
    out: &mut Writer,
) -> io::Result<()> {
    const SIZE: usize = 4096;
    /// Bass and kick sit in the middle as well, below any voice.
    const LOWEST: f32 = 130.0;
    const HIGHEST: f32 = 15_000.0;
    let bins = SIZE / 2 + 1;
    let hertz = |k: usize| k as f32 * RATE as f32 / SIZE as f32;
    // Narrower means that less besides the voice is taken.
    let from = 0.9 - 0.45 * strength.clamp(0.0, 1.0);
    let mut masks = vec![0.0f32; bins];
    let mut smooth = vec![0.0f32; bins];
    process(pcm, stretch, SIZE, 4, out, |[left, right]| {
        for k in 0..bins {
            let (l, r) = (left[k], right[k]);
            let total = l.norm_sqr() + r.norm_sqr();
            let alike = if total > 1e-12 {
                2.0 * (l * r.conj()).re / total
            } else {
                0.0
            };
            let edge = if hertz(k) < LOWEST || hertz(k) > HIGHEST {
                0.0
            } else {
                1.0
            };
            let mask = ((alike - from) / (1.0 - from)).clamp(0.0, 1.0) * edge;
            // Quick to open and slower to close, like a voice.
            let blend = if mask > masks[k] { 0.7 } else { 0.35 };
            masks[k] += (mask - masks[k]) * blend;
        }
        for k in 0..bins {
            let near = &masks[k.saturating_sub(1)..(k + 2).min(bins)];
            smooth[k] = near.iter().sum::<f32>() / near.len() as f32;
        }
        for (k, mask) in smooth.iter().enumerate() {
            let middle = (left[k] + right[k]) * (0.5 * mask);
            match keep {
                Part::Voice => (left[k], right[k]) = (middle, middle),
                Part::Music => {
                    left[k] -= middle;
                    right[k] -= middle;
                }
            }
        }
    })
}

/// Whether both sides are the same, so that there is no middle to tell apart.
pub fn is_mono(pcm: &Pcm, stretch: Stretch) -> bool {
    let mut audio = vec![[0.0; 2]; READ];
    let (mut apart, mut total) = (0.0f64, 0.0f64);
    let steps = 60;
    for i in 0..steps {
        let at = stretch.frames().saturating_sub(READ) * i / steps;
        pcm.read(frames(stretch.from) + at as i64, &mut audio);
        for [left, right] in &audio {
            apart += f64::from(left - right).powi(2);
            total += f64::from(left * left + right * right);
        }
    }
    apart <= total * 1e-5
}

struct Fourier {
    window: Vec<f32>,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    real: Vec<f32>,
    spectra: [Vec<Complex32>; 2],
}

impl Fourier {
    fn new(size: usize) -> Self {
        let mut planner = RealFftPlanner::new();
        let blank = || vec![Complex32::default(); size / 2 + 1];
        Self {
            // The square root of a Hann window, because it is applied on the way in and out.
            window: (0..size)
                .map(|i| (std::f32::consts::PI * i as f32 / size as f32).sin())
                .collect(),
            forward: planner.plan_fft_forward(size),
            inverse: planner.plan_fft_inverse(size),
            real: vec![0.0; size],
            spectra: [blank(), blank()],
        }
    }

    fn forward(&mut self, audio: &[Frame]) -> &mut [Vec<Complex32>; 2] {
        for (side, spectrum) in self.spectra.iter_mut().enumerate() {
            for ((x, frame), w) in self.real.iter_mut().zip(audio).zip(&self.window) {
                *x = frame[side] * w;
            }
            self.forward
                .process(&mut self.real, spectrum)
                .expect("buffers match the planned size");
        }
        &mut self.spectra
    }

    /// Adds the changed spectra to `sum`.
    fn add_back(&mut self, sum: &mut [Frame], scale: f32) {
        for (side, spectrum) in self.spectra.iter_mut().enumerate() {
            if let [first, .., last] = &mut spectrum[..] {
                (first.im, last.im) = (0.0, 0.0);
            }
            self.inverse
                .process(spectrum, &mut self.real)
                .expect("buffers match the planned size");
            for ((frame, x), w) in sum.iter_mut().zip(&self.real).zip(&self.window) {
                frame[side] += x * w * scale;
            }
        }
    }
}

/// Runs a stretch through overlapping spectra.
fn process(
    pcm: &Pcm,
    stretch: Stretch,
    size: usize,
    overlap: usize,
    out: &mut Writer,
    mut change: impl FnMut(&mut [Vec<Complex32>; 2]),
) -> io::Result<()> {
    let hop = size / overlap;
    let mut fourier = Fourier::new(size);
    let scale = 2.0 / (overlap * size) as f32;
    let mut audio = vec![[0.0; 2]; size];
    let mut sum = vec![[0.0; 2]; size];
    let total = stretch.frames();
    // A few frames early, so that slow parts have settled by the time it counts.
    let lead = size + 8 * hop;
    let start = frames(stretch.from) - lead as i64;
    let mut at = 0;
    while at < lead + total {
        pcm.read(start + at as i64, &mut audio);
        change(fourier.forward(&audio));
        fourier.add_back(&mut sum, scale);
        let first = lead.saturating_sub(at).min(hop);
        let last = (lead + total - at).min(hop);
        if first < last {
            out.push(&sum[first..last])?;
        }
        sum.copy_within(hop.., 0);
        sum[size - hop..].fill([0.0; 2]);
        at += hop;
    }
    Ok(())
}

/// Stretches with nothing to hear, in seconds. `below` is how far under the loudest moment, in dB.
pub fn silences(pcm: &Pcm, stretch: Stretch, below: f32, shortest: f64) -> Vec<(f64, f64)> {
    const STEP: usize = 480;
    /// Left at both sides, so that no word loses its start or its end.
    const MARGIN: f64 = 0.06;
    let count = stretch.frames().div_ceil(STEP);
    let mut audio = vec![[0.0; 2]; STEP];
    let levels: Vec<f32> = (0..count)
        .map(|i| {
            pcm.read(frames(stretch.from) + (i * STEP) as i64, &mut audio);
            let energy: f32 = audio.iter().flatten().map(|x| x * x).sum();
            (energy / (2 * STEP) as f32).sqrt()
        })
        .collect();
    let loudest = levels.iter().copied().fold(0.0, f32::max);
    let limit = (loudest * 10f32.powf(-below / 20.0)).max(2e-5);
    let step = STEP as f64 / RATE;
    let mut found = Vec::new();
    let mut since = None;
    for i in 0..=count {
        let is_quiet = levels.get(i).is_some_and(|level| *level < limit);
        match (since, is_quiet) {
            (None, true) => since = Some(i),
            (Some(first), false) => {
                since = None;
                let whole = |at: usize| stretch.from + at as f64 * step;
                let from = if first == 0 {
                    whole(0)
                } else {
                    whole(first) + MARGIN
                };
                let to = if i == count {
                    stretch.to
                } else {
                    whole(i) - MARGIN
                };
                if to - from >= shortest {
                    found.push((from, to));
                }
            }
            _ => {}
        }
    }
    found
}

/// Loudness in LUFS and highest sample. Listens to at most five minutes.
pub fn loudness(pcm: &Pcm, stretch: Stretch) -> (f32, f32) {
    let count = stretch.frames().min(frames(300.0) as usize);
    let mut audio = vec![[0.0; 2]; count.max(1)];
    pcm.read(frames(stretch.from), &mut audio);
    let analysis = yapdeck_engine::analyse(audio.as_flattened());
    (analysis.loudness, analysis.peak)
}

/// Sounds that are made up instead of recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// The one that covers up swear words.
    Beep,
    Noise,
}

pub fn make(what: Made, seconds: f64, hertz: f32, out: &mut Writer) -> io::Result<()> {
    let total = frames(seconds.clamp(0.02, 600.0)) as usize;
    let edge = (total as f32 / 4.0).min(240.0);
    let step = std::f64::consts::TAU * f64::from(hertz.clamp(20.0, 18_000.0)) / RATE;
    let mut random = 0x2545_F491u32;
    let mut block = Vec::with_capacity(READ);
    for i in 0..total {
        let sample = match what {
            Made::Beep => (step * i as f64).sin() as f32 * 0.35,
            Made::Noise => {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                (random as f32 / u32::MAX as f32 - 0.5) * 0.3
            }
        };
        let level = (i as f32 / edge)
            .min((total - 1 - i) as f32 / edge)
            .min(1.0);
        block.push([sample * level; 2]);
        if block.len() == READ {
            out.push(&block)?;
            block.clear();
        }
    }
    out.push(&block)
}
