use super::track::{hit, Phase, Track};
use crate::primitives::{soft_clip, Filter, Noise, Oscillator, Shape};

fn tom(track: &mut Track, at: f32, hz: f32, level: f32) {
    let rate = track.rate;
    let (mut skin, mut overtone) = (Phase::default(), Phase::default());
    let mut noise = Noise::new((hz * 10.0) as u32);
    track.add(at, 0.6, |t| {
        let bend = 1.0 + 0.55 * (-t / 0.03).exp();
        let body = skin.sine(hz * bend, rate) * hit(t, 0.001, 0.13);
        let ring = overtone.sine(hz * 1.6 * bend, rate) * hit(t, 0.001, 0.06) * 0.4;
        let stick = noise.white() * hit(t, 0.0003, 0.004) * 0.5;
        soft_clip(1.6 * (body + ring + stick)) * level
    });
}

fn snare(track: &mut Track, at: f32, level: f32, seed: u32) {
    let rate = track.rate;
    let mut noise = Noise::new(seed);
    let (mut skin, mut overtone) = (Phase::default(), Phase::default());
    let mut wires = Filter::new(Shape::HighPass, rate, 1_400.0, 0.7, 0.0);
    track.add(at, 0.3, |t| {
        let body = skin.sine(185.0 + 60.0 * (-t / 0.01).exp(), rate) * hit(t, 0.0005, 0.045);
        let ring = overtone.sine(331.0, rate) * hit(t, 0.0005, 0.03) * 0.5;
        let rattle = wires.next(noise.white()) * hit(t, 0.0008, 0.075) * 0.7;
        (body + ring + rattle) * level
    });
}

fn cymbal(track: &mut Track, at: f32, seconds: f32, level: f32) {
    let rate = track.rate;
    // Multiplying unrelated square waves gives the dense, tuneless ring of a metal plate.
    let mut plates =
        [(1_083.0, 3_517.0), (1_461.0, 4_273.0), (1_790.0, 2_891.0), (2_237.0, 5_119.0)].map(
            |(low, high)| {
                let (mut a, mut b) = (Oscillator::default(), Oscillator::default());
                a.set(rate, low);
                b.set(rate, high);
                (a, b)
            },
        );
    let mut noise = Noise::new(77);
    let mut bright = Filter::new(Shape::HighPass, rate, 5_200.0, 0.8, 0.0);
    let mut body = Filter::new(Shape::HighPass, rate, 2_600.0, 0.7, 0.0);
    track.add(at, seconds, |t| {
        let metal = plates.iter_mut().map(|(a, b)| a.square() * b.square()).sum::<f32>() * 0.06;
        let hiss = noise.white();
        let wash = body.next(metal + hiss * 0.35) * hit(t, 0.002, seconds * 0.26);
        let splash = bright.next(hiss) * hit(t, 0.0008, 0.09) * 0.9;
        (wash + splash) * level
    });
}

/// Ba-dum-tss.
pub(super) fn rimshot(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 1.9);
    snare(&mut track, 0.0, 0.8, 3);
    tom(&mut track, 0.17, 118.0, 1.0);
    tom(&mut track, 0.47, 72.0, 0.9);
    cymbal(&mut track, 0.47, 1.4, 0.75);
    track.effect("reverb", &[("size", 22.0), ("decay", 0.6), ("predelay", 5.0), ("mix", 14.0)]);
    track.finish()
}

/// Tension on a snare, then the crash.
pub(super) fn drum_roll(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 3.9);
    const ROLL: f32 = 2.15;
    let mut random = Noise::new(12);
    let (mut at, mut stroke) = (0.0, 0);
    while at < ROLL {
        let progress = at / ROLL;
        // Two hands never play exactly alike.
        let hand = if stroke % 2 == 0 { 1.0 } else { 0.8 };
        let level = (0.16 + 0.55 * progress.powf(1.7)) * hand * random.range(0.85, 1.1);
        snare(&mut track, at, level, 100 + stroke);
        at += random.range(0.92, 1.08) / 27.0;
        stroke += 1;
    }
    tom(&mut track, ROLL + 0.05, 62.0, 1.3);
    snare(&mut track, ROLL + 0.05, 1.0, 5);
    cymbal(&mut track, ROLL + 0.05, 1.65, 1.1);
    track.effect("reverb", &[("size", 40.0), ("decay", 1.0), ("mix", 16.0)]);
    track.finish()
}

/// One enormous, slightly rude bass hit.
pub(super) fn deep_boom(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 2.4);
    let (mut sub, mut knock) = (Phase::default(), Phase::default());
    let mut noise = Noise::new(2);
    let mut dust = Filter::new(Shape::LowPass, rate, 700.0, 0.7, 0.0);
    track.add(0.0, 1.6, |t| {
        let low = sub.sine(47.0 + 95.0 * (-t / 0.035).exp(), rate) * hit(t, 0.002, 0.42);
        let mid = knock.sine(170.0 + 240.0 * (-t / 0.02).exp(), rate) * hit(t, 0.001, 0.07);
        // Saturation adds the overtones that let small speakers suggest the bass.
        let drum = soft_clip(2.8 * low + 1.3 * mid);
        drum + dust.next(noise.white()) * hit(t, 0.001, 0.05) * 0.8
    });
    track.effect("reverb", &[("size", 85.0), ("decay", 2.2), ("damping", 1800.0), ("mix", 38.0)]);
    track.finish()
}
