//! A phase vocoder that is told where to look. Every quarter of a block it cuts a grain out of the
//! song, turns the phases of its partials so that they go on where the last grain left them, and
//! adds it to the result.
//!
//! All bins around a partial turn together (Laroche and Dolson 1999), and so do all channels, which
//! keeps the stereo image and lets stems add up. How far is measured with a second grain, cut
//! exactly one step before the new one, instead of guessed from the last one. So the speed may change
//! at any time without a trace.

use crate::{attack::Attack, formant::Formants, tape::Reader, tape::Tape};
use realfft::{num_complex::Complex32, ComplexToReal, RealFftPlanner, RealToComplex};
use std::{f32::consts::TAU, sync::Arc};

/// Grains that lie over each other.
pub const OVERLAP: usize = 4;
/// Seconds in which a grain fades out before an attack that is not its own.
const FADE: f32 = 0.001;
/// Partials that get louder than this much with an attack begin anew with it.
const NEW: f32 = 1.5;

pub struct Vocoder {
    block: usize,
    window: Vec<f32>,
    /// The window of the grain at hand, which ends at the next attack.
    cut: Vec<f32>,
    fade: f32,
    forward: Arc<dyn RealToComplex<f32>>,
    backward: Arc<dyn ComplexToReal<f32>>,
    scratch: Vec<Complex32>,
    /// One after the other for each channel, like all that follows.
    grains: Vec<f32>,
    now: Vec<Complex32>,
    /// One step earlier in the song, and what was made of that moment.
    before: Vec<Complex32>,
    made: Vec<Complex32>,
    is_first: bool,
    powers: Vec<f32>,
    peaks: Vec<usize>,
    pub reader: Reader,
    formants: Formants,
    pub keep_formants: bool,
    /// Grains that are not complete yet.
    sum: Vec<f32>,
    /// How much of a whole they are.
    weight: Vec<f32>,
}

impl Vocoder {
    pub fn new(channels: usize, block: usize, rate: f32) -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(block);
        let backward = planner.plan_fft_inverse(block);
        let scratch = forward.get_scratch_len().max(backward.get_scratch_len());
        let bins = block / 2 + 1;
        // Squared and added up they are 1, after both transforms.
        let scale = (block as f32 * 0.375 * OVERLAP as f32).sqrt().recip();
        let window = (0..block)
            .map(|n| (0.5 - 0.5 * (TAU * n as f32 / block as f32).cos()) * scale)
            .collect();
        Self {
            block,
            cut: vec![0.0; block],
            window,
            fade: FADE * rate,
            forward,
            backward,
            scratch: vec![Complex32::default(); scratch],
            grains: vec![0.0; channels * block],
            now: vec![Complex32::default(); channels * bins],
            before: vec![Complex32::default(); channels * bins],
            made: vec![Complex32::default(); channels * bins],
            is_first: true,
            powers: vec![0.0; bins],
            peaks: Vec::with_capacity(bins),
            reader: Reader::new(),
            formants: Formants::new(&mut planner, block, rate),
            keep_formants: false,
            sum: vec![0.0; channels * block],
            weight: vec![0.0; block],
        }
    }

    pub fn clear(&mut self) {
        self.is_first = true;
        self.sum.fill(0.0);
        self.weight.fill(0.0);
    }

    /// What is complete, for each channel: the first quarter of the block.
    pub fn made(&self, channel: usize) -> impl Iterator<Item = f32> + '_ {
        // Next to an attack there are fewer grains.
        let sum = &self.sum[channel * self.block..][..self.block / OVERLAP];
        sum.iter()
            .zip(&self.weight)
            .map(|(sum, weight)| sum / weight.max(0.1))
    }

    /// Goes on by a step, with the grain around `middle`.
    ///
    /// Grains before an attack end there, because turned phases would smear it into the moment
    /// before it is heard.
    pub fn step(&mut self, tape: &Tape, middle: i64, attack: Option<Attack>) {
        let hop = self.block / OVERLAP;
        for sum in self
            .sum
            .chunks_mut(self.block)
            .chain([&mut self.weight[..]])
        {
            sum.copy_within(hop.., 0);
            sum[self.block - hop..].fill(0.0);
        }
        let end = |back: usize| {
            let ahead = attack.map_or(f64::MAX, |attack| attack.ahead);
            (ahead / self.reader.ratio()) as f32 + (self.block / 2 + back) as f32
        };
        let (end_now, end_before) = (end(0), end(hop));
        if !self.is_first {
            self.shorten(end_before);
            std::mem::swap(&mut self.now, &mut self.before);
            self.look(tape, middle, hop);
            std::mem::swap(&mut self.now, &mut self.before);
        }
        let is_attack = attack.is_some_and(|attack| attack.is_now);
        self.shorten(if is_attack { f32::MAX } else { end_now });
        self.look(tape, middle, 0);
        let size = self.block as f32;
        for ((weight, cut), w) in self.weight.iter_mut().zip(&self.cut).zip(&self.window) {
            *weight += cut * w * size;
        }
        let bins = self.powers.len();
        self.powers.fill(0.0);
        for spectrum in self.now.chunks(bins) {
            for (power, bin) in self.powers.iter_mut().zip(spectrum) {
                *power += bin.norm_sqr();
            }
        }
        if !self.is_first {
            self.turn(is_attack);
        }
        self.is_first = false;
        self.made.copy_from_slice(&self.now);

        let shapes = self.keep_formants && self.reader.ratio() != 1.0;
        if shapes {
            self.formants
                .listen(&self.powers, self.reader.ratio() as f32);
        }
        let spectra = self.now.chunks_mut(bins);
        for ((spectrum, grain), sum) in spectra
            .zip(self.grains.chunks_mut(self.block))
            .zip(self.sum.chunks_mut(self.block))
        {
            if shapes {
                spectrum
                    .iter_mut()
                    .zip(&self.formants.gains)
                    .for_each(|(bin, gain)| *bin *= gain);
            }
            // These have no phase.
            spectrum[0].im = 0.0;
            spectrum[bins - 1].im = 0.0;
            // Neither this nor the way there fails with buffers of the right size.
            let _ = self
                .backward
                .process_with_scratch(spectrum, grain, &mut self.scratch);
            for ((sum, x), w) in sum.iter_mut().zip(grain).zip(&self.window) {
                *sum += *x * w;
            }
        }
    }

    /// Ends the window at a place in it.
    fn shorten(&mut self, end: f32) {
        self.cut.copy_from_slice(&self.window);
        let from = (end - self.fade).clamp(0.0, self.block as f32) as usize;
        for (n, w) in self.cut.iter_mut().enumerate().skip(from) {
            *w *= ((end - n as f32) / self.fade).clamp(0.0, 1.0);
        }
    }

    /// Fills `now` with the spectrum of a grain that lies `back` frames of the result earlier.
    fn look(&mut self, tape: &Tape, middle: i64, back: usize) {
        self.reader
            .cut(tape, middle, back, &self.cut, &mut self.grains);
        let spectra = self.now.chunks_mut(self.powers.len());
        for (grain, spectrum) in self.grains.chunks_mut(self.block).zip(spectra) {
            let _ = self
                .forward
                .process_with_scratch(grain, spectrum, &mut self.scratch);
        }
    }

    /// Turns every partial of `now` so that it goes on from `made`.
    fn turn(&mut self, is_attack: bool) {
        let bins = self.powers.len();
        let powers = &self.powers;
        self.peaks.clear();
        self.peaks.extend((2..bins - 2).filter(|k| {
            let around = &powers[k - 2..=k + 2];
            around.iter().all(|power| *power <= powers[*k])
        }));
        let mut from = 0;
        for n in 0..self.peaks.len() {
            let peak = self.peaks[n];
            // Partials meet where it is quietest between them.
            let to = self.peaks.get(n + 1).map_or(bins, |next| {
                let quietest = (peak..*next).min_by(|a, b| powers[*a].total_cmp(&powers[*b]));
                quietest.map_or(*next, |k| k + 1)
            });
            let spectra = self.made.chunks(bins).zip(self.before.chunks(bins));
            let turn: Complex32 = spectra
                .map(|(made, before)| made[peak] * before[peak].conj())
                .sum();
            let size = turn.norm();
            let is_new = is_attack && {
                let before = self.before.chunks(bins);
                let past: f32 = before
                    .flat_map(|bins| &bins[from..to])
                    .map(Complex32::norm_sqr)
                    .sum();
                powers[from..to].iter().sum::<f32>() > NEW * past
            };
            // Broken sound does not get in here either.
            if !is_new && size > 1e-20 && size.is_finite() {
                let turn = turn / size;
                for spectrum in self.now.chunks_mut(bins) {
                    spectrum[from..to].iter_mut().for_each(|bin| *bin *= turn);
                }
            }
            from = to;
        }
    }
}
