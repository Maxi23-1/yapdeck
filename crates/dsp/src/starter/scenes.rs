use std::f32::consts::TAU;

use super::track::{hit, hold, Phase, Track};
use crate::primitives::{Filter, Noise, Oscillator, Shape, Svf};

/// The sound of nobody laughing.
pub(super) fn crickets(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 3.8);
    // (first chirp, time between chirps, pitch, level) for a near and a far cricket.
    for (first, spacing, hz, level) in [(0.05, 0.62, 4_350.0, 1.0), (0.36, 0.83, 4_920.0, 0.28)] {
        let mut wing = Phase::default();
        let mut at = first;
        while at < 3.3 {
            for pulse in 0..4 {
                let loud = level * [0.6, 0.85, 1.0, 0.9][pulse];
                track.add(at + pulse as f32 * 0.043, 0.034, |t| {
                    let shape = (t / 0.034 * std::f32::consts::PI).sin().powi(2);
                    // Teeth on the wing: a fast flutter on top of the tone.
                    let teeth = 0.75 + 0.25 * (TAU * 310.0 * t).sin();
                    wing.sine(hz * (1.0 - 0.6 * t), rate) * shape * teeth * loud
                });
            }
            at += spacing;
        }
    }
    let mut noise = Noise::new(31);
    let mut air = Filter::new(Shape::LowPass, rate, 420.0, 0.6, 0.0);
    track.add(0.0, 3.8, |t| air.next(noise.white()) * 0.05 * hold(t, 3.8, 0.4, 0.5));
    track.effect("reverb", &[("size", 60.0), ("decay", 0.8), ("mix", 12.0)]);
    track.finish()
}

/// Lub-dub, getting faster, over a tone that keeps climbing.
pub(super) fn heartbeat(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 4.0);
    let mut at = 0.08;
    let mut spacing = 0.86;
    while at < 3.7 {
        for (delay, hz, level) in [(0.0, 52.0, 1.0), (0.21 * spacing / 0.86 + 0.04, 66.0, 0.72)] {
            let (mut thump, mut knock) = (Phase::default(), Phase::default());
            track.add(at + delay, 0.32, |t| {
                let bend = 1.0 + 0.9 * (-t / 0.022).exp();
                let low = thump.sine(hz * bend, rate) * hit(t, 0.004, 0.075);
                // Small speakers cannot play the thump itself, only its overtones.
                let chest = knock.sine(hz * 2.6 * bend, rate) * hit(t, 0.003, 0.035);
                (low + 0.55 * chest) * level
            });
        }
        at += spacing;
        spacing *= 0.88;
    }
    let mut strings = [Oscillator::at(0.0), Oscillator::at(0.4)];
    let mut bow = Svf::default();
    let mut shiver = Phase::default();
    track.add(0.3, 3.65, |t| {
        let u = t / 3.65;
        let hz = 311.1 * (u * 0.75).exp2();
        strings[0].set(rate, hz);
        strings[1].set(rate, hz * 1.059);
        bow.set(rate, 700.0 + 2_200.0 * u, 0.9);
        let x = strings[0].saw() + strings[1].saw();
        let tremolo = 0.65 + 0.35 * shiver.sine(13.0, rate);
        bow.next(x).0 * tremolo * 0.10 * u * u * hold(t, 3.65, 0.5, 0.05)
    });
    track.effect("reverb", &[("size", 55.0), ("decay", 1.2), ("damping", 3000.0), ("mix", 14.0)]);
    track.finish()
}

/// A room full of people who liked it.
pub(super) fn applause(rate: f32) -> Vec<f32> {
    const LENGTH: f32 = 3.9;
    let mut track = Track::new(rate, LENGTH);
    let mut random = Noise::new(404);
    // Everybody claps at their own tempo, joins a bit later and gives up at some point.
    for person in 0..46 {
        let tempo = random.range(0.17, 0.27);
        let palm = random.range(750.0, 2_100.0);
        let distance = random.unit();
        let level = 0.9 - 0.75 * distance;
        let mut at = random.range(0.0, 0.55) * random.unit();
        let stop = LENGTH - 0.25 - random.range(0.0, 1.5) * random.unit();
        while at < stop {
            let mut hands = Svf::default();
            hands.set(rate, palm * random.range(0.92, 1.08), 1.3);
            let mut noise = Noise::new(person * 7_919 + (at * 1_000.0) as u32);
            let loud = level * random.range(0.6, 1.0);
            track.add(at, 0.06, |t| {
                let (low, band, _) = hands.next(noise.white());
                (band + 0.3 * low) * hit(t, 0.0006, 0.0085) * loud
            });
            at += tempo * random.range(0.9, 1.1);
        }
    }
    // Two approving whistles from the back.
    for (at, low, high) in [(0.75, 1_500.0, 2_700.0), (2.0, 1_700.0, 3_000.0)] {
        let mut whistle = Phase::default();
        track.add(at, 0.62, |t| {
            let bend = if t < 0.26 { t / 0.26 } else { (1.0 - (t - 0.26) / 0.30).max(0.1) };
            let gap = if (0.22..0.27).contains(&t) { 0.15 } else { 1.0 };
            whistle.sine(low + (high - low) * bend, rate) * hold(t, 0.62, 0.03, 0.12) * gap * 0.16
        });
    }
    track.effect("reverb", &[("size", 50.0), ("decay", 0.9), ("mix", 24.0)]);
    track.finish()
}
