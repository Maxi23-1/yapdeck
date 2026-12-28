//! What the filter line and the bass line of a clip do to its sound.

use crate::{project::line_at, Clip, Frame, RATE};
use yapdeck_dsp::{Filter, Shape};

/// Below this it is bass, in hertz.
const LOW: f32 = 220.0;
/// Frames that share one setting.
const STEP: usize = 16;
/// Closer to the middle than this, the filter comes in instead of moving.
const REST: f32 = 0.04;

pub(crate) struct Tone {
    /// Two in a row for each ear.
    sweep: [[Filter; 2]; 2],
    is_high: bool,
    /// Splits off the bass so that both sides together are flat again: twice low, twice high.
    lows: [[Filter; 2]; 2],
    highs: [[Filter; 2]; 2],
}

impl Default for Tone {
    fn default() -> Self {
        let pair = |shape| {
            let filter = Filter::new(shape, RATE as f32, LOW, Filter::BUTTERWORTH_2, 0.0);
            [[filter; 2]; 2]
        };
        Self {
            sweep: [[Filter::default(); 2]; 2],
            is_high: true,
            lows: pair(Shape::LowPass),
            highs: pair(Shape::HighPass),
        }
    }
}

impl Tone {
    /// `at` is where `audio` begins, in seconds after the start of the clip.
    pub fn process(&mut self, clip: &Clip, at: f64, audio: &mut [Frame]) {
        let moment = |n: usize| (at + n as f64 / RATE).max(0.0);
        if !clip.bass.is_empty() {
            for (piece, frames) in audio.chunks_mut(STEP).enumerate() {
                let from = line_at(&clip.bass, moment(piece * STEP), 1.0);
                let to = line_at(&clip.bass, moment((piece + 1) * STEP), 1.0);
                for (n, frame) in frames.iter_mut().enumerate() {
                    let level = from + (to - from) * n as f32 / STEP as f32;
                    self.split(frame, level);
                }
            }
        }
        if !clip.sweep.is_empty() {
            for (piece, frames) in audio.chunks_mut(STEP).enumerate() {
                let from = line_at(&clip.sweep, moment(piece * STEP), 0.0);
                let to = line_at(&clip.sweep, moment((piece + 1) * STEP), 0.0);
                self.filter(frames, from, to);
            }
        }
    }

    fn split(&mut self, frame: &mut Frame, level: f32) {
        for (side, x) in frame.iter_mut().enumerate() {
            let low = self.lows[side].iter_mut().fold(*x, |x, f| f.next(x));
            let high = self.highs[side].iter_mut().fold(*x, |x, f| f.next(x));
            *x = low * level + high;
        }
    }

    fn filter(&mut self, frames: &mut [Frame], from: f32, to: f32) {
        let value = (from + to) / 2.0;
        if value != 0.0 && (value > 0.0) != self.is_high {
            self.is_high = value > 0.0;
            self.sweep.iter_mut().flatten().for_each(Filter::reset);
        }
        let way = value.abs().min(1.0);
        let (shape, hertz) = if self.is_high {
            (Shape::HighPass, 20.0 * 400f32.powf(way))
        } else {
            (Shape::LowPass, 20_000.0 * 0.0045f32.powf(way))
        };
        // The edge sings a little, most of all half way.
        let edge = 0.6 + 0.9 * (way * std::f32::consts::PI).sin();
        for side in &mut self.sweep {
            side[0].set(shape, RATE as f32, hertz, 0.62, 0.0);
            side[1].set(shape, RATE as f32, hertz, edge, 0.0);
        }
        let share = |value: f32| (value.abs() / REST).min(1.0);
        let (from, to) = (share(from), share(to));
        for (n, frame) in frames.iter_mut().enumerate() {
            let wet = from + (to - from) * n as f32 / STEP as f32;
            for (side, x) in frame.iter_mut().enumerate() {
                let filtered = self.sweep[side].iter_mut().fold(*x, |x, f| f.next(x));
                *x += (filtered - *x) * wet;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(hertz: f32, clip: &Clip) -> f32 {
        let mut audio: Vec<Frame> = (0..48_000)
            .map(|n| [(n as f32 * hertz * std::f32::consts::TAU / 48_000.0).sin(); 2])
            .collect();
        let mut tone = Tone::default();
        // In uneven blocks, as they come.
        let mut at = 0;
        for block in audio.chunks_mut(500) {
            tone.process(clip, f64::from(at) / RATE, block);
            at += block.len() as i32;
        }
        let end = &audio[24_000..];
        (end.iter().map(|frame| frame[0] * frame[0]).sum::<f32>() / 12_000.0).sqrt()
    }

    #[test]
    fn the_bass_goes_and_the_rest_stays() {
        let bass = |level: f32| Clip {
            bass: vec![(0.0, level)],
            ..Clip::default()
        };
        assert!(level(60.0, &bass(0.0)) < 0.01);
        assert!((level(2000.0, &bass(0.0)) - 1.0).abs() < 0.02);
        for hertz in [60.0, 220.0, 2000.0] {
            let whole = level(hertz, &bass(1.0));
            assert!((whole - 1.0).abs() < 0.03, "{hertz}: {whole}");
        }
    }

    #[test]
    fn the_filter_takes_one_end_or_the_other() {
        let sweep = |value: f32| Clip {
            sweep: vec![(0.0, value)],
            ..Clip::default()
        };
        assert!((level(500.0, &sweep(0.0)) - 1.0).abs() < 1e-3);
        assert!(level(100.0, &sweep(0.6)) < 0.05 && level(9000.0, &sweep(0.6)) > 0.8);
        assert!(level(9000.0, &sweep(-0.6)) < 0.05 && level(100.0, &sweep(-0.6)) > 0.8);
    }
}
