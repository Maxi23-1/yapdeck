//! Each effect does what its name says.

mod common;
#[path = "common/measure.rs"]
mod measure;

use std::f32::consts::TAU;

use common::{db, loudness, rms, speech, vowel, Random, VOWELS};
use measure::{fundamental, periodicity};
use yapdeck_dsp::{Chain, EffectConfig};

const RATE: f32 = 48_000.0;
/// Trackers and envelopes have settled after this many samples.
const SETTLED: usize = 14_400;

fn apply(input: &[f32], kind: &str, params: &[(&str, f32)]) -> Vec<f32> {
    let params = params.iter().map(|&(id, v)| (id.to_string(), v)).collect();
    let mut audio = input.to_vec();
    Chain::new(RATE, &[EffectConfig { kind: kind.into(), enabled: true, params }])
        .process(&mut audio);
    audio
}

fn sine(hz: f32, level: f32, seconds: f32) -> Vec<f32> {
    (0..(RATE * seconds) as usize).map(|i| level * (TAU * hz * i as f32 / RATE).sin()).collect()
}

fn hum(hz: f32) -> Vec<f32> {
    vowel(RATE, 1.2, VOWELS[1], |_| hz)
}

fn gain_db(output: &[f32], input: &[f32]) -> f32 {
    db(rms(&output[SETTLED..])) - db(rms(&input[SETTLED..]))
}

fn cents_from(audio: &[f32], hz: f32) -> f32 {
    1200.0 * (fundamental(&audio[SETTLED..SETTLED + 20_000], RATE, hz) / hz).log2()
}

#[test]
fn autotune_lands_on_the_scale() {
    // B flat is not in C major; sung slightly flat it belongs to A, slightly sharp to B.
    for (sung, expected) in [(229.0, 220.0), (238.0, 246.94), (131.0, 130.81), (205.0, 196.0)] {
        let output = apply(&hum(sung), "autotune", &[("key", 0.0), ("scale", 1.0), ("speed", 0.0)]);
        let error = cents_from(&output, expected);
        assert!(error.abs() < 4.0, "{sung} Hz ended {error} cents from {expected} Hz");
    }
    let untouched = apply(&hum(229.0), "autotune", &[("amount", 0.0)]);
    assert!(cents_from(&untouched, 229.0).abs() < 4.0);
}

#[test]
fn melody_sings_the_tune() {
    let plain = [("vibrato", 0.0), ("glide", 0.0), ("tempo", 40.0)];
    // Tunes that begin on the key, on its fifth, and on another key.
    for (tune, key, expected) in [(0.0, 0.0, 130.81), (4.0, 0.0, 196.0), (0.0, 7.0, 98.0)] {
        let params = [&plain[..], &[("tune", tune), ("key", key)]].concat();
        // The second note of each tune is the first one again.
        let output = apply(&hum(134.0), "melody", &params);
        let error = cents_from(&output, expected);
        assert!(error.abs() < 6.0, "tune {tune} in key {key}: {error} cents from {expected} Hz");
    }
}

#[test]
fn robot_ignores_the_melody() {
    let glide = vowel(RATE, 1.2, VOWELS[0], |t| 110.0 + 60.0 * t);
    let output = apply(&glide, "robot", &[("note", 140.0)]);
    assert!(cents_from(&output, 140.0).abs() < 5.0);
}

#[test]
fn harmonizer_and_octaver_sing_their_intervals() {
    let input = hum(150.0);
    let fifth = [("voices", 1.0), ("voice1", 7.0), ("dry", 0.0), ("drift", 0.0)];
    let output = apply(&input, "harmonizer", &fifth);
    assert!(cents_from(&output, 224.74).abs() < 5.0);
    let output = apply(&input, "octaver", &[("dry", 0.0), ("down", 100.0)]);
    assert!(cents_from(&output, 75.0).abs() < 5.0);
}

#[test]
fn whisper_has_no_pitch() {
    let input = hum(150.0);
    let output = apply(&input, "whisper", &[]);
    let tone = periodicity(&output[SETTLED..], RATE / 150.0);
    assert!(tone < 0.4, "whisper still repeats: {tone}");
    let change = gain_db(&output, &input);
    assert!(change > -20.0, "{change} dB");
}

#[test]
fn vocoder_sings_its_own_note() {
    let output = apply(&hum(150.0), "vocoder", &[("note", 98.0)]);
    assert!(cents_from(&output, 98.0).abs() < 5.0);
}

#[test]
fn noise_suppression_removes_noise_and_keeps_the_voice() {
    let mut random = Random(99);
    let hiss: Vec<f32> = (0..144_000).map(|_| 0.01 * random.white()).collect();
    let mut low = 0.0;
    let fan: Vec<f32> = (0..144_000)
        .map(|_| {
            low += (0.2 * random.white() - low) * 0.03;
            low
        })
        .collect();
    for (name, noise) in [("hiss", hiss), ("fan", fan)] {
        let output = apply(&noise, "denoise", &[]);
        let reduction = db(rms(&output[72_000..])) - db(rms(&noise));
        assert!(reduction < -18.0, "{name} only fell by {reduction} dB");
    }
    let voice = speech(RATE, 2.0);
    let change = gain_db(&apply(&voice, "denoise", &[]), &voice);
    assert!(change > -4.0, "speech fell by {change} dB");
}

#[test]
fn dynamics_follow_their_settings() {
    let (quiet, loud) = (sine(300.0, 0.002, 1.0), sine(300.0, 0.4, 1.0));
    assert!(gain_db(&apply(&quiet, "gate", &[]), &quiet) < -40.0);
    assert!(gain_db(&apply(&loud, "gate", &[]), &loud).abs() < 0.2);

    let settings = [("threshold", -30.0), ("ratio", 4.0), ("makeup", 0.0)];
    let range = |kind, params: &[(&str, f32)]| {
        let soft = sine(300.0, 0.05, 1.0);
        gain_db(&apply(&soft, kind, params), &soft) - gain_db(&apply(&loud, kind, params), &loud)
    };
    // 18 dB apart, both above the threshold: a 4:1 ratio leaves 4.5 dB.
    let squeezed = range("compressor", &settings);
    assert!((squeezed - 13.5).abs() < 1.5, "{squeezed} dB of compression");

    let limited = apply(&loud, "gain", &[("gain", 20.0), ("ceiling", -6.0)]);
    let peak = limited.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak <= 0.502, "peak {peak}");
}

#[test]
fn equalizer_bands_have_the_promised_gain() {
    for (hz, params, expected) in [
        (60.0, vec![("bass", 12.0)], 12.0),
        (10_000.0, vec![("treble", -9.0)], -9.0),
        (1_000.0, vec![("mid", 10.0)], 10.0),
        (300.0, vec![("low_cut", 300.0)], -3.0),
        (2_000.0, vec![("high_cut", 2_000.0)], -3.0),
        (1_000.0, vec![], 0.0),
    ] {
        let input = sine(hz, 0.05, 0.8);
        let gain = gain_db(&apply(&input, "eq", &params), &input);
        assert!((gain - expected).abs() < 0.8, "{params:?} at {hz} Hz: {gain} dB");
    }
}

#[test]
fn small_speaker_cuts_both_ends() {
    let gain = |hz: f32| {
        let input = sine(hz, 0.1, 0.8);
        gain_db(&apply(&input, "radio", &[("grit", 0.0), ("honk", 0.0)]), &input)
    };
    assert!(gain(100.0) < -30.0 && gain(12_000.0) < -30.0);
    assert!(gain(1_000.0).abs() < 1.0);
}

#[test]
fn reverb_decays_at_the_requested_speed() {
    let mut click = vec![0.0; (RATE * 6.0) as usize];
    click[0] = 0.9;
    for decay in [0.6, 1.5, 4.0] {
        let settings = [("decay", decay), ("size", 50.0), ("damping", 16_000.0), ("mix", 100.0)];
        let output = apply(&click, "reverb", &settings);
        let mut remaining: Vec<f32> = output
            .iter()
            .rev()
            .scan(0.0, |sum, x| {
                *sum += x * x;
                Some(*sum)
            })
            .collect();
        remaining.reverse();
        let falls_below = |level: f32| {
            let limit = remaining[0] * 10f32.powf(level / 10.0);
            remaining.iter().position(|&e| e < limit).unwrap() as f32 / RATE
        };
        let measured = 2.0 * (falls_below(-35.0) - falls_below(-5.0));
        let ratio = measured / decay;
        assert!((0.7..1.3).contains(&ratio), "asked for {decay} s, measured {measured} s");
    }
}

#[test]
fn invert_mirrors_tones_and_leaves_nothing_else() {
    for (mirror, hz) in [(3_000.0, 400.0), (3_000.0, 2_200.0), (5_000.0, 1_000.0)] {
        let output = apply(&sine(hz, 0.2, 1.0), "invert", &[("mirror", mirror)]);
        let settled = &output[SETTLED..];
        let tone = |hz: f32| {
            let (s, c) = settled.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, x)| {
                let (sin, cos) = (TAU * hz * (i % 48_000) as f32 / RATE).sin_cos();
                (s + x * sin, c + x * cos)
            });
            db(f32::hypot(s, c) * 2.0 / settled.len() as f32)
        };
        let mirrored = tone(mirror - hz);
        assert!((-20.0..-13.0).contains(&mirrored), "{hz} Hz in {mirror}: {mirrored} dB");
        for (name, other) in [("original", hz), ("sum", mirror + hz), ("mirror", mirror)] {
            assert!(tone(other) < mirrored - 38.0, "{hz} Hz in {mirror}: {name} {}", tone(other));
        }
    }
    let input = speech(RATE, 0.5);
    let flipped = apply(&input, "invert", &[("what", 1.0), ("mix", 50.0)]);
    assert!(flipped.iter().zip(&input).all(|(y, x)| *y == -x));
}

/// Seconds of the first and the last sample that can be heard.
fn heard(audio: &[f32]) -> (f32, f32) {
    let first = audio.iter().position(|x| x.abs() > 0.01).unwrap();
    let last = audio.iter().rposition(|x| x.abs() > 0.01).unwrap();
    (first as f32 / RATE, last as f32 / RATE)
}

/// A second of silence, a phrase, and time to catch up.
fn phrase(seconds: f32) -> Vec<f32> {
    let mut audio = vec![0.0; RATE as usize];
    audio.extend(vowel(RATE, seconds, VOWELS[0], |_| 130.0));
    audio.resize((RATE * 9.0) as usize, 0.0);
    audio
}

#[test]
fn slower_speech_takes_longer_and_keeps_its_pitch() {
    for speed in [0.5, 0.7, 0.9] {
        let output = apply(&phrase(1.5), "tempo", &[("speed", speed), ("wait", 4.0)]);
        let (from, to) = heard(&output);
        assert!((1.0..1.05).contains(&from), "{speed}x starts at {from} s");
        let length = to - from;
        assert!((length - 1.5 / speed).abs() < 0.06, "{speed}x lasts {length} s");
        let middle = &output[(RATE * 1.3) as usize..][..20_000];
        let error = 1200.0 * (fundamental(middle, RATE, 130.0) / 130.0).log2();
        assert!(error.abs() < 6.0, "{speed}x: {error} cents");
    }
}

#[test]
fn faster_speech_starts_late_and_ends_on_time() {
    for speed in [1.25, 1.6, 2.0] {
        let output = apply(&phrase(1.5), "tempo", &[("speed", speed)]);
        let (from, to) = heard(&output);
        let length = to - from;
        assert!((length - 1.5 / speed).abs() < 0.08, "{speed}x lasts {length} s");
        assert!(to < 2.5 + 0.8, "{speed}x ends at {to} s");
        let middle = &output[((from + 0.2) * RATE) as usize..][..16_000];
        let error = 1200.0 * (fundamental(middle, RATE, 130.0) / 130.0).log2();
        assert!(error.abs() < 6.0, "{speed}x: {error} cents");
    }
}

#[test]
fn slow_speech_catches_up_in_pauses_and_is_never_too_late() {
    let word = |at: f32| -> Vec<f32> {
        let mut audio = phrase(3.0);
        let click = vowel(RATE, 0.3, VOWELS[1], |_| 130.0);
        audio[(at * RATE) as usize..][..click.len()].copy_from_slice(&click);
        audio
    };
    // The phrase ends at 4 s. Half as fast, it is still going on at 6 s.
    let params = [("speed", 0.5), ("wait", 2.0)];
    let output = apply(&word(8.0), "tempo", &params);
    let late = heard(&output[(7.0 * RATE) as usize..]).0 - 1.0;
    assert!((0.0..0.05).contains(&late), "still {late} s late after a pause");
    let (_, end) = heard(&output[..(7.0 * RATE) as usize]);
    assert!(end < 6.2, "the phrase ends {} s late", end - 4.0);
}

#[test]
fn echo_repeats_on_time() {
    let mut click = vec![0.0; 48_000];
    click[0] = 0.8;
    let output = apply(&click, "echo", &[("time", 250.0), ("tone", 16_000.0)]);
    let loudest =
        (100..output.len()).max_by(|&a, &b| output[a].abs().total_cmp(&output[b].abs())).unwrap();
    assert!((loudest as f32 - 0.25 * RATE).abs() < 3.0, "echo after {loudest} samples");
}

#[test]
fn every_atmosphere_is_about_as_loud_as_its_setting() {
    for place in 0..10 {
        let settings = [("place", place as f32), ("level", -20.0)];
        let output = apply(&vec![0.0; 6 * 48_000], "ambience", &settings);
        let level = loudness(&output, RATE);
        assert!((level + 36.0).abs() < 3.0, "place {place}: {level} LUFS");
        let gated = [("place", place as f32), ("level", -20.0), ("gated", 100.0)];
        assert!(db(rms(&apply(&vec![0.0; 48_000], "ambience", &gated))) < -80.0);
    }
}
