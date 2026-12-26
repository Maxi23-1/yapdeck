//! Time-stretching with a phase vocoder.
//!
//! Every output frame is taken from the input at the matching moment and rotated so that it
//! continues the frame before it. The rotation is found per spectral peak and shared by the bins
//! around it and by all channels, which keeps the sound solid and the stereo image in place.
//! Attacks are played at their original speed, and the time is made up between them.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

const FRAME_S: f32 = 0.064;
const OVERLAP: usize = 4;
/// An attack is protected from slightly before to well after it starts.
const BEFORE_ATTACK_S: f32 = 0.012;
const AFTER_ATTACK_S: f32 = 0.045;
const ATTACK_SPACING_S: f32 = 0.09;

/// Makes `channels` longer by `factor` without changing their pitch.
pub(super) fn stretch(channels: &[Vec<f32>], sample_rate: f32, factor: f32) -> Vec<Vec<f32>> {
    let length = channels[0].len();
    let output_length = (length as f64 * f64::from(factor)).round() as usize;
    if length == 0 {
        return channels.to_vec();
    }
    let mut vocoder = Vocoder::new(channels, sample_rate);
    let map = TimeMap::new(channels, sample_rate, f64::from(factor), vocoder.hop as f64);
    let mut output = vec![vec![0.0; output_length + 2 * vocoder.size]; channels.len()];
    let mut weight = vec![0.0; output_length + 2 * vocoder.size];

    for start in (0..output_length + vocoder.size).step_by(vocoder.hop) {
        // Frames are placed by their centre; the output is padded by half a frame in front.
        let (position, attack) = map.input_position(start as f64);
        vocoder.advance(position, attack);
        vocoder.overlap_add(&mut output, &mut weight, start);
    }
    let lead = vocoder.size / 2;
    for channel in &mut output {
        for (y, w) in channel.iter_mut().zip(&weight) {
            *y /= w.max(0.1);
        }
        channel.drain(..lead);
        channel.truncate(output_length);
    }
    output
}

struct Vocoder<'a> {
    input: &'a [Vec<f32>],
    size: usize,
    hop: usize,
    window: Vec<f32>,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    scratch: Vec<f32>,
    /// Spectra per channel: the input one hop before the current position, the input at the
    /// position, and what was last sent to the output.
    before: Vec<Vec<Complex32>>,
    current: Vec<Vec<Complex32>>,
    sent: Vec<Vec<Complex32>>,
    loudness: Vec<f32>,
    rotation: Vec<Complex32>,
}

impl<'a> Vocoder<'a> {
    fn new(input: &'a [Vec<f32>], sample_rate: f32) -> Self {
        // A multiple of 1024 keeps the FFT fast; 48 kHz gives 3072.
        let size = ((FRAME_S * sample_rate / 1024.0).round().max(1.0) * 1024.0) as usize;
        let mut planner = RealFftPlanner::new();
        let bins = size / 2 + 1;
        let spectra = || vec![vec![Complex32::default(); bins]; input.len()];
        Self {
            input,
            size,
            hop: size / OVERLAP,
            window: (0..size)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
                .collect(),
            forward: planner.plan_fft_forward(size),
            inverse: planner.plan_fft_inverse(size),
            scratch: vec![0.0; size],
            before: spectra(),
            current: spectra(),
            sent: spectra(),
            loudness: vec![0.0; bins],
            rotation: vec![Complex32::new(1.0, 0.0); bins],
        }
    }

    /// Computes the next output spectrum from the input around `position`.
    fn advance(&mut self, position: f64, attack: bool) {
        let centre = position.round() as i64;
        for c in 0..self.input.len() {
            self.analyse(c, centre - self.hop as i64, true);
            self.analyse(c, centre, false);
        }
        if attack {
            self.rotation.fill(Complex32::new(1.0, 0.0));
        } else {
            self.find_rotation();
        }
        for (sent, current) in self.sent.iter_mut().zip(&self.current) {
            for ((y, x), r) in sent.iter_mut().zip(current).zip(&self.rotation) {
                *y = x * r;
            }
        }
    }

    fn analyse(&mut self, channel: usize, centre: i64, before: bool) {
        let first = centre - (self.size / 2) as i64;
        let input = &self.input[channel];
        for (i, (slot, w)) in self.scratch.iter_mut().zip(&self.window).enumerate() {
            let index = first + i as i64;
            let x = usize::try_from(index).ok().and_then(|i| input.get(i)).copied();
            *slot = x.unwrap_or(0.0) * w;
        }
        let spectrum = if before { &mut self.before } else { &mut self.current };
        self.forward
            .process(&mut self.scratch, &mut spectrum[channel])
            .expect("buffers match the planned size");
    }

    fn find_rotation(&mut self) {
        let bins = self.loudness.len();
        for k in 0..bins {
            self.loudness[k] = self.current.iter().map(|spectrum| spectrum[k].norm_sqr()).sum();
        }
        let turn = |k: usize| {
            // How far the output has drifted from the input one hop ago, weighted by loudness.
            let pairs = self.sent.iter().zip(&self.before);
            let drift: Complex32 = pairs.map(|(y, x)| y[k] * x[k].conj()).sum();
            let size = drift.norm();
            if size > 1e-12 {
                drift / size
            } else {
                Complex32::new(1.0, 0.0)
            }
        };
        let l = &self.loudness;
        let is_peak = |k: usize| {
            let from = k.saturating_sub(2);
            let to = (k + 2).min(bins - 1);
            (from..=to).all(|other| l[k] >= l[other])
        };
        let mut region_start = 0;
        let mut peak = (0..bins).find(|&k| is_peak(k));
        while let Some(current) = peak {
            let next = (current + 1..bins).find(|&k| is_peak(k));
            // Regions meet at the quietest bin between two peaks.
            let region_end = match next {
                Some(next) => {
                    (current..next).min_by(|&a, &b| l[a].total_cmp(&l[b])).map_or(next, |k| k + 1)
                }
                None => bins,
            };
            self.rotation[region_start..region_end].fill(turn(current));
            region_start = region_end;
            peak = next;
        }
    }

    fn overlap_add(&mut self, output: &mut [Vec<f32>], weight: &mut [f32], start: usize) {
        for (channel, spectrum) in output.iter_mut().zip(&self.sent) {
            // The inverse transform overwrites its input, and `sent` is needed for the next frame.
            let mut spectrum = spectrum.clone();
            spectrum[0].im = 0.0;
            if let Some(last) = spectrum.last_mut() {
                last.im = 0.0;
            }
            self.inverse
                .process(&mut spectrum, &mut self.scratch)
                .expect("buffers match the planned size");
            let scale = 1.0 / self.size as f32;
            for ((y, x), w) in channel[start..].iter_mut().zip(&self.scratch).zip(&self.window) {
                *y += x * w * scale;
            }
        }
        for (sum, w) in weight[start..].iter_mut().zip(&self.window) {
            *sum += w * w;
        }
    }
}

/// Which input moment each output moment shows.
struct TimeMap {
    /// Matching (output, input) moments, with straight lines in between.
    points: Vec<(f64, f64)>,
    /// Output moments of the attacks.
    attacks: Vec<f64>,
    hop: f64,
}

impl TimeMap {
    fn new(channels: &[Vec<f32>], sample_rate: f32, factor: f64, hop: f64) -> Self {
        let length = channels[0].len() as f64;
        let before = f64::from(BEFORE_ATTACK_S * sample_rate);
        let after = f64::from(AFTER_ATTACK_S * sample_rate);

        let mut points = vec![(0.0, 0.0)];
        let mut attacks = Vec::new();
        for onset in find_attacks(channels, sample_rate) {
            let (from, to) = (onset - before, onset + after);
            let &(last_out, last_in) = points.last().unwrap_or(&(0.0, 0.0));
            // The attack itself lands exactly where a plain stretch would put it.
            let out_from = onset * factor - before;
            let gap = (out_from - last_out) / (from - last_in);
            let usual = gap / factor;
            if from <= last_in || !(0.5..2.0).contains(&usual) || to >= length {
                continue;
            }
            points.push((out_from, from));
            points.push((out_from + to - from, to));
            attacks.push(onset * factor);
        }
        points.push((length * factor, length));
        Self { points, attacks, hop }
    }

    /// Input position for an output moment, and whether a new attack starts there.
    fn input_position(&self, output: f64) -> (f64, bool) {
        let next = self.points.partition_point(|p| p.0 <= output).clamp(1, self.points.len() - 1);
        let ((o0, i0), (o1, i1)) = (self.points[next - 1], self.points[next]);
        let slope = if o1 > o0 { (i1 - i0) / (o1 - o0) } else { 1.0 };
        let index = self.attacks.partition_point(|&a| a <= output - self.hop / 2.0);
        let attack = self.attacks.get(index).is_some_and(|&a| a <= output + self.hop / 2.0);
        (i0 + (output - o0) * slope, attack || output == 0.0)
    }
}

/// Finds sudden rises in loudness, mostly of the highs, where drums and consonants start.
fn find_attacks(channels: &[Vec<f32>], sample_rate: f32) -> Vec<f64> {
    let step = (0.004 * sample_rate) as usize;
    let length = channels[0].len();
    let mut energy = vec![0.0f32; length / step];
    for channel in channels {
        for (i, block) in energy.iter_mut().enumerate() {
            let samples = &channel[i * step..(i + 1) * step];
            // The difference between neighbours favours high frequencies.
            let highs: f32 = samples.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
            *block += highs + 0.02 * samples.iter().map(|x| x * x).sum::<f32>();
        }
    }
    let mut attacks: Vec<f64> = Vec::new();
    for i in 2..energy.len().saturating_sub(1) {
        let around = &energy[i.saturating_sub(10)..i - 1];
        let background = around.iter().sum::<f32>() / around.len().max(1) as f32;
        let floor = 1e-6 * step as f32;
        let jump = energy[i] / (background + floor);
        let rising = energy[i] > 1.5 * energy[i - 1];
        let time = (i * step) as f64;
        let far = attacks
            .last()
            .is_none_or(|&last| time - last > f64::from(ATTACK_SPACING_S * sample_rate));
        if jump > 6.0 && rising && far {
            attacks.push(time);
        }
    }
    attacks
}
