use std::f32::consts::TAU;

use super::track::{hit, hold, Phase, Track};
use crate::primitives::{soft_clip, Filter, Noise, Oscillator, Shape, Svf};

/// Detuned saws playing one note.
struct Section {
    rate: f32,
    voices: Vec<Oscillator>,
    detune: f32,
}

impl Section {
    fn new(rate: f32, voices: usize, detune: f32) -> Self {
        let voices = (0..voices).map(|i| Oscillator::at(i as f32 * 0.391 % 1.0)).collect();
        Self { rate, voices, detune }
    }

    fn next(&mut self, hz: f32) -> f32 {
        let last = (self.voices.len() - 1).max(1) as f32;
        let mut sum = 0.0;
        for (i, voice) in self.voices.iter_mut().enumerate() {
            let offset = (i as f32 / last - 0.5) * self.detune;
            voice.set(self.rate, hz * (1.0 + offset));
            sum += voice.saw();
        }
        sum / (self.voices.len() as f32).sqrt()
    }
}

/// Bwap bwap bwaaaaap.
pub(super) fn air_horn(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 1.95);
    let blasts = [(0.0, 0.13), (0.18, 0.13), (0.36, 0.13), (0.56, 1.05)];
    for (at, length) in blasts {
        for (hz, level) in [(415.3, 1.0), (523.3, 0.85), (622.3, 0.8), (207.6, 0.35)] {
            let mut horn = Section::new(rate, 3, 0.012);
            let mut throat = Svf::default();
            throat.set(rate, 1_750.0, 1.1);
            track.add(at, length, |t| {
                // Air pressure builds up and collapses, dragging the pitch along.
                let pressure = 1.0 - 0.13 * (-t / 0.022).exp();
                let release = ((t - length + 0.09) / 0.09).clamp(0.0, 1.0);
                let x = horn.next(hz * pressure * (1.0 - 0.10 * release * release));
                let (low, band, _) = throat.next(x);
                soft_clip(1.7 * (0.55 * low + 1.1 * band)) * hold(t, length, 0.008, 0.04) * level
            });
        }
    }
    track.effect("distortion", &[("drive", 10.0), ("tone", 6500.0)]);
    track.effect("reverb", &[("size", 45.0), ("decay", 0.9), ("mix", 20.0)]);
    track.finish()
}

/// Wah, wah, wah, waaaah.
pub(super) fn sad_trombone(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 3.7);
    let notes = [(0.0, 0.42, 293.7), (0.50, 0.42, 277.2), (1.0, 0.42, 261.6), (1.5, 1.75, 246.9)];
    for (index, (at, length, hz)) in notes.into_iter().enumerate() {
        let last = index == 3;
        let mut horn = Section::new(rate, 2, 0.004);
        let mut bell = Svf::default();
        let mut plunger = Svf::default();
        let mut shake = Phase::default();
        track.add(at, length, |t| {
            let u = t / length;
            let sadness = if last { u } else { 0.0 };
            let vibrato = 1.0 + 0.030 * sadness.min(0.6) * shake.sine(5.2, rate);
            let slide = 1.0 - 0.045 * (-t / 0.035).exp();
            let droop = 1.0 - 0.10 * (sadness - 0.55).max(0.0) / 0.45;
            // The plunger opens and closes: that is the "wah".
            let open = (u * std::f32::consts::PI).sin().powf(0.7);
            plunger.set(rate, 380.0 + 1_150.0 * open, 1.5);
            bell.set(rate, 950.0 + 900.0 * open, 1.2);
            let x = horn.next(hz * vibrato * slide * droop);
            let (low, band, _) = plunger.next(x);
            let wah = 0.7 * low + 0.8 * band + 0.35 * bell.next(x).1;
            soft_clip(1.3 * wah) * hold(t, length, 0.035, if last { 0.5 } else { 0.07 })
        });
    }
    track.effect("reverb", &[("size", 40.0), ("decay", 1.1), ("mix", 18.0)]);
    track.finish()
}

/// Something terrible has been revealed.
pub(super) fn dramatic_sting(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 4.0);
    // D minor, D minor, then a diminished chord that refuses to resolve.
    let chords: [(f32, f32, &[f32]); 3] = [
        (0.0, 0.26, &[73.4, 146.8, 174.6, 220.0, 293.7]),
        (0.42, 0.26, &[73.4, 146.8, 174.6, 220.0, 293.7]),
        (0.84, 2.1, &[69.3, 138.6, 164.8, 196.0, 233.1, 277.2, 554.4]),
    ];
    for (at, length, notes) in chords {
        for &hz in notes {
            let mut section = Section::new(rate, 4, 0.011);
            let mut tone = Filter::new(Shape::LowPass, rate, 2_300.0, 0.8, 0.0);
            let mut shake = Phase::default();
            track.add(at, length, |t| {
                let tremolo =
                    1.0 - 0.28 * (0.5 + 0.5 * shake.sine(11.0, rate)) * (t * 2.0).min(1.0);
                let accent = 1.0 + 1.1 * (-t / 0.09).exp();
                tone.next(section.next(hz)) * hold(t, length, 0.012, 0.16) * tremolo * accent * 0.3
            });
        }
        let mut timpani = Phase::default();
        let mut skin = Phase::default();
        let level = if length > 1.0 { 1.9 } else { 1.2 };
        track.add(at, 1.2, |t| {
            let bend = 1.0 + 0.25 * (-t / 0.03).exp();
            let low = timpani.sine(notes[0] * bend, rate) * hit(t, 0.002, 0.34);
            (low + 0.45 * skin.sine(notes[0] * 1.504 * bend, rate) * hit(t, 0.002, 0.2)) * level
        });
    }
    track.effect("reverb", &[("size", 75.0), ("decay", 2.0), ("damping", 4500.0), ("mix", 28.0)]);
    track.finish()
}

/// A quick run up and a sparkle on top.
pub(super) fn level_up(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 1.7);
    let notes = [523.3, 659.3, 784.0, 1046.5, 1318.5, 1568.0];
    for (i, hz) in notes.into_iter().enumerate() {
        let last = i == notes.len() - 1;
        let (length, decay) = if last { (0.9, 0.32) } else { (0.16, 0.10) };
        let mut lead = Oscillator::default();
        let mut second = Oscillator::default();
        let mut shake = Phase::default();
        track.add(i as f32 * 0.072, length, |t| {
            let vibrato = 1.0 + if last { 0.006 * shake.sine(7.0, rate) } else { 0.0 };
            lead.set(rate, hz * vibrato);
            second.set(rate, hz * 0.75 * vibrato);
            let chord = if last { 0.5 * second.square() } else { 0.0 };
            (lead.square() + chord) * hit(t, 0.002, decay) * 0.5
        });
    }
    let mut random = Noise::new(20);
    for i in 0..14 {
        let hz = 2_093.0 * [1.0, 1.26, 1.498, 2.0][i % 4] * random.range(0.998, 1.002);
        let mut spark = Phase::default();
        let level = random.range(0.08, 0.2);
        track.add(0.45 + i as f32 * 0.045, 0.3, |t| {
            spark.sine(hz, rate) * hit(t, 0.002, 0.06) * level
        });
    }
    track.effect("echo", &[("time", 145.0), ("feedback", 30.0), ("mix", 16.0)]);
    track.finish()
}

/// Ehhh-EHHHH.
pub(super) fn wrong_buzzer(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 1.0);
    for (at, length, hz) in [(0.0, 0.2, 138.0), (0.27, 0.62, 116.5)] {
        let mut buzz = Section::new(rate, 2, 0.055);
        let mut fifth = Section::new(rate, 1, 0.0);
        let mut box_tone = Filter::new(Shape::Peak, rate, 720.0, 1.2, 9.0);
        let mut top = Filter::new(Shape::LowPass, rate, 3_600.0, 0.7, 0.0);
        track.add(at, length, |t| {
            let x = buzz.next(hz) + 0.6 * fifth.next(hz * 1.414);
            top.next(box_tone.next(soft_clip(2.2 * x))) * hold(t, length, 0.004, 0.012)
        });
    }
    track.finish()
}

/// Correct, order up, or dinner is ready.
pub(super) fn ding(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 2.1);
    // Partials of a small bell; pairs slightly apart make it shimmer.
    let partials = [
        (1.0, 1.0, 0.62),
        (1.002, 0.5, 0.60),
        (2.0, 0.22, 0.40),
        (2.76, 0.42, 0.26),
        (2.765, 0.2, 0.25),
        (5.40, 0.24, 0.11),
        (8.93, 0.12, 0.05),
    ];
    for (ratio, level, decay) in partials {
        track.add(0.0, 2.0, |t| (TAU * 1_318.5 * ratio * t).sin() * hit(t, 0.0008, decay) * level);
    }
    let mut noise = Noise::new(9);
    track.add(0.0, 0.02, |t| noise.white() * hit(t, 0.0002, 0.0015) * 0.7);
    track.effect("reverb", &[("size", 30.0), ("decay", 1.1), ("damping", 9000.0), ("mix", 12.0)]);
    track.finish()
}
