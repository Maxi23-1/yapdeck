use std::f32::consts::TAU;

use super::track::{hit, hold, Phase, Track};
use crate::primitives::{hermite, soft_clip, Filter, Noise, Oscillator, Shape, Svf};

/// A hollow wooden knock on somebody's head.
pub(super) fn bonk(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 0.55);
    // Partials of a short, thick wooden bar; the lowest one sags as the wood gives in.
    for (hz, decay, level) in
        [(392.0, 0.085, 1.0), (1070.0, 0.040, 0.55), (1985.0, 0.022, 0.35), (3260.0, 0.010, 0.2)]
    {
        let mut phase = Phase::default();
        track.add(0.0, 0.5, |t| {
            let sag = 1.0 + 0.35 * (-t / 0.018).exp();
            phase.sine(hz * sag, rate) * hit(t, 0.0008, decay) * level
        });
    }
    let mut thump = Phase::default();
    track.add(0.0, 0.3, |t| {
        thump.sine(95.0 + 160.0 * (-t / 0.02).exp(), rate) * hit(t, 0.001, 0.06) * 0.7
    });
    let mut noise = Noise::new(1);
    track.add(0.0, 0.02, |t| noise.white() * hit(t, 0.0003, 0.002) * 0.6);
    track.effect("reverb", &[("size", 8.0), ("decay", 0.25), ("predelay", 0.0), ("mix", 14.0)]);
    track.finish()
}

/// A big spring, let go.
pub(super) fn boing(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 1.3);
    let (mut pitch, mut swing, mut twang) = (Phase::default(), Phase::default(), Svf::default());
    track.add(0.0, 1.25, |t| {
        // The spring swings faster and less far as it settles.
        let wobble = swing.sine(7.0 + 13.0 * t, rate) * (-t / 0.42).exp();
        let hz = 150.0 * (1.0 + 0.10 * t) * (1.1 * wobble).exp2();
        let p = pitch.advance(hz, rate) * TAU;
        let wave = p.sin() + 0.6 * (2.0 * p).sin() + 0.45 * (3.0 * p).sin() + 0.3 * (5.0 * p).sin();
        twang.set(rate, 700.0 + 900.0 * (0.5 + 0.5 * wobble), 3.5);
        let (low, band, _) = twang.next(wave);
        (0.5 * low + 0.9 * band) * hit(t, 0.004, 0.38)
    });
    track.effect("reverb", &[("size", 15.0), ("decay", 0.4), ("mix", 12.0)]);
    track.finish()
}

/// Somebody grabs the record: two quick scrubs of a piece of music.
pub(super) fn record_scratch(rate: f32) -> Vec<f32> {
    // The "music" under the needle is a chord with some hiss on it.
    let mut noise = Noise::new(8);
    let mut strings: Vec<Oscillator> = [220.0, 277.2, 329.6, 440.0, 659.3]
        .iter()
        .map(|&hz| {
            let mut string = Oscillator::default();
            string.set(rate, hz);
            string
        })
        .collect();
    let groove: Vec<f32> = (0..rate as usize)
        .map(|_| strings.iter_mut().map(Oscillator::saw).sum::<f32>() * 0.22 + noise.white() * 0.5)
        .collect();

    let mut track = Track::new(rate, 0.95);
    let mut position = 0.45 * rate;
    let mut needle = Filter::new(Shape::HighPass, rate, 380.0, 0.8, 0.0);
    let mut edge = Filter::new(Shape::Peak, rate, 2_300.0, 1.0, 9.0);
    // Each push of the hand as (start, length, speed); negative pulls the record back.
    let pushes = [(0.0, 0.13, 3.4), (0.14, 0.10, -3.8), (0.27, 0.42, 4.2)];
    track.add(0.0, 0.8, |t| {
        let speed: f32 = pushes
            .iter()
            .filter(|(start, length, _)| (*start..start + length).contains(&t))
            .map(|(start, length, speed)| {
                let u = (t - start) / length;
                // Quick to start, slower to let go.
                speed * (u.powf(0.55) * std::f32::consts::PI).sin()
            })
            .sum();
        position = (position + speed).clamp(2.0, rate - 4.0);
        let i = position as usize;
        let x = hermite(groove[i - 1], groove[i], groove[i + 1], groove[i + 2], position.fract());
        let y = edge.next(needle.next(x)) * (speed.abs() / 2.5).min(1.0);
        soft_clip(1.4 * y)
    });
    track.finish()
}

/// Three shots, pew pew pew.
pub(super) fn laser(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 0.95);
    for (at, top, level) in [(0.0, 3_400.0, 1.0), (0.17, 3_100.0, 0.9), (0.34, 3_700.0, 1.0)] {
        let (mut a, mut b) = (Phase::default(), Phase::default());
        track.add(at, 0.3, |t| {
            let hz = 170.0 + (top - 170.0) * (-t / 0.045).exp();
            let tone = a.sine(hz, rate) + 0.45 * b.sine(hz * 2.01, rate);
            soft_clip(1.8 * tone) * hit(t, 0.001, 0.085) * level
        });
    }
    track.effect("echo", &[("time", 95.0), ("feedback", 35.0), ("mix", 18.0)]);
    track.finish()
}

/// Something falls off a cliff and lands.
pub(super) fn slide_whistle(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 2.0);
    const FALL: f32 = 1.45;
    let (mut tone, mut shake) = (Phase::default(), Phase::default());
    let mut noise = Noise::new(4);
    let mut breath = Svf::default();
    track.add(0.0, FALL, |t| {
        let u = t / FALL;
        let vibrato = 1.0 + 0.022 * shake.sine(6.5, rate) * (0.4 + u);
        // A short scoop up before gravity notices.
        let hz = if t < 0.16 {
            1_250.0 + 650.0 * (t / 0.16 * std::f32::consts::FRAC_PI_2).sin()
        } else {
            1_900.0 * (0.17f32).powf(((t - 0.16) / (FALL - 0.16)).powf(1.25))
        };
        let p = tone.advance(hz * vibrato, rate) * TAU;
        breath.set(rate, hz, 6.0);
        let air = breath.next(noise.white()).1;
        let wave = p.sin() + 0.16 * (2.0 * p).sin() + 0.10 * (3.0 * p).sin();
        (wave * 0.8 + air * 0.45) * hold(t, FALL, 0.03, 0.05) * (1.0 - 0.35 * u)
    });
    let mut thud = Phase::default();
    let mut dust = Filter::new(Shape::LowPass, rate, 900.0, 0.7, 0.0);
    track.add(FALL + 0.09, 0.4, |t| {
        let body = thud.sine(60.0 + 130.0 * (-t / 0.03).exp(), rate) * hit(t, 0.002, 0.10);
        body * 1.3 + dust.next(noise.white()) * hit(t, 0.001, 0.05) * 1.2
    });
    track.effect("reverb", &[("size", 25.0), ("decay", 0.7), ("mix", 14.0)]);
    track.finish()
}

/// The oldest joke there is.
pub(super) fn whoopee_cushion(rate: f32) -> Vec<f32> {
    let mut track = Track::new(rate, 1.05);
    const LENGTH: f32 = 0.95;
    let mut noise = Noise::new(66);
    let mut flap = 0.0f32;
    let (mut hz, mut strength) = (90.0, 1.0);
    let mut rubber = [Svf::default(), Svf::default()];
    rubber[0].set(rate, 260.0, 2.2);
    rubber[1].set(rate, 820.0, 3.0);
    track.add(0.0, LENGTH, |t| {
        let u = t / LENGTH;
        flap += hz / rate;
        if flap >= 1.0 {
            flap -= 1.0;
            // Every flap of the rubber is a bit different, more so at the end.
            let glide = 128.0 - 62.0 * u + 34.0 * (u * 9.0).sin() * u;
            hz = glide * (1.0 + (0.05 + 0.30 * u * u) * noise.white());
            strength = 1.0 - (0.15 + 0.6 * u) * noise.unit();
        }
        let puff = (-flap * 6.5).exp() * (1.0 - (-flap * 60.0).exp()) * strength;
        let source = puff * (1.0 + 0.5 * noise.white()) - 0.12;
        let body = rubber[0].next(source).1 + 0.8 * rubber[1].next(source).1;
        soft_clip(3.2 * body) * hold(t, LENGTH, 0.012, 0.10)
    });
    track.effect("eq", &[("low_cut", 70.0), ("treble", -4.0)]);
    track.finish()
}
