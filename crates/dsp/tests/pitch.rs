//! Accuracy and smoothness of the voice pitch shifter on synthetic vowels.

mod common;
#[path = "common/measure.rs"]
mod measure;

use std::f32::consts::TAU;

use common::{db, rms, speech, vowel, VOWELS};
use measure::{flutter_db, formants, fundamental, periodicity};
use yapdeck_dsp::{Chain, EffectConfig};

const RATE: f32 = 48_000.0;

fn pitch_chain(rate: f32, pitch: f32, formant: f32) -> Chain {
    let params = [("pitch".into(), pitch), ("formant".into(), formant)].into();
    Chain::new(rate, &[EffectConfig { kind: "pitch".into(), enabled: true, params }])
}

/// Shifts a sound and drops the first 200 ms, where the tracker settles.
fn shift(input: &[f32], rate: f32, pitch: f32, formant: f32) -> Vec<f32> {
    let mut audio = input.to_vec();
    pitch_chain(rate, pitch, formant).process(&mut audio);
    audio.split_off((0.2 * rate) as usize)
}

fn cents(a: f32, b: f32) -> f32 {
    1200.0 * (a / b).log2()
}

fn ratio(semitones: f32) -> f32 {
    2f32.powf(semitones / 12.0)
}

/// Largest jump in slope, which is what a click looks like.
fn sharpest_corner(audio: &[f32]) -> f32 {
    audio.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn neutral_settings_only_delay() {
    let input = speech(RATE, 2.0);
    let mut output = input.clone();
    let mut chain = pitch_chain(RATE, 0.0, 0.0);
    chain.process(&mut output);
    let latency = chain.latency();
    assert!(latency as f32 <= 0.025 * RATE, "latency is {latency} samples");
    for (i, (x, y)) in input.iter().zip(&output[latency..]).enumerate() {
        assert!((x - y).abs() < 1e-6, "sample {i}: {x} became {y}");
    }
}

#[test]
fn hits_the_requested_pitch_at_a_steady_level() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for hz in [75.0, 100.0, 140.0, 220.0, 330.0, 480.0] {
            let input = vowel(rate, 1.0, VOWELS[0], |_| hz);
            for pitch in [-24.0, -12.0, -5.0, -1.0, 1.0, 5.0, 12.0, 24.0] {
                let output = shift(&input, rate, pitch, 0.0);
                let expected = hz * ratio(pitch);
                let period = rate / expected;
                let name = format!("{hz} Hz by {pitch} st at {rate}");

                let error =
                    cents(fundamental(&output[..(0.4 * rate) as usize], rate, expected), expected);
                assert!(error.abs() < 3.0, "{name}: {error} cents off");
                let level = db(rms(&output)) - db(rms(&input));
                // Above the first formants a whistle has nothing left to amplify.
                let tolerance = if expected < 1_200.0 { 3.0 } else { 16.0 };
                assert!(level.abs() < tolerance, "{name}: level changed by {level} dB");
                let window = (period * (0.03 * rate / period).ceil()).round() as usize;
                let flutter = flutter_db(&output, window);
                assert!(flutter < 0.3, "{name}: level flutters by {flutter} dB");
                let steadiness = periodicity(&output, period);
                assert!(steadiness > 0.99, "{name}: periodicity is only {steadiness}");
            }
        }
    }
}

#[test]
fn pitch_leaves_formants_alone_and_formant_moves_them() {
    for vowel_formants in [VOWELS[0], VOWELS[1]] {
        let targets = &vowel_formants[..3];
        let input = vowel(RATE, 1.2, vowel_formants, |_| 100.0);
        let reference = formants(&input, RATE, targets);
        for (pitch, formant) in [
            (-12.0, 0.0),
            (-5.0, 0.0),
            (4.0, 0.0),
            (0.0, 5.0),
            (0.0, -5.0),
            (-7.0, -3.0),
            (3.0, 4.0),
        ] {
            let output = shift(&input, RATE, pitch, formant);
            let expected: Vec<f32> = reference.iter().map(|hz| hz * ratio(formant)).collect();
            for (found, wanted) in formants(&output, RATE, &expected).iter().zip(&expected) {
                let error = cents(*found, *wanted);
                assert!(
                    error.abs() < 130.0,
                    "pitch {pitch}, formant {formant}: {found} Hz instead of {wanted} Hz"
                );
            }
        }
    }
}

#[test]
fn follows_vibrato_and_glides() {
    let pitch_of = |t: f32| 130.0 * ratio(0.6 * (TAU * 5.5 * t).sin() + 5.0 * t);
    let input = vowel(RATE, 1.5, VOWELS[1], pitch_of);
    let output = shift(&input, RATE, 7.0, 0.0);
    // Check short pieces against the pitch the input had 20 ms earlier.
    let piece = (0.035 * RATE) as usize;
    let mut errors: Vec<f32> = output
        .chunks_exact(piece)
        .enumerate()
        .map(|(i, audio)| {
            let time = 0.2 - 0.02 + (i as f32 + 0.5) * piece as f32 / RATE;
            let expected = pitch_of(time) * ratio(7.0);
            cents(fundamental(audio, RATE, expected), expected).abs()
        })
        .collect();
    errors.sort_by(f32::total_cmp);
    let (median, worst) = (errors[errors.len() / 2], errors[errors.len() - 1]);
    assert!(median < 15.0 && worst < 60.0, "median {median}, worst {worst} cents");
}

#[test]
fn speech_with_consonants_has_no_clicks() {
    let input = speech(RATE, 4.0);
    let limit = sharpest_corner(&input);
    for (pitch, formant) in [(-12.0, 0.0), (-5.0, -2.0), (4.0, 2.0), (12.0, 0.0)] {
        let output = shift(&input, RATE, pitch, formant);
        // Raising formants legitimately steepens every slope.
        let allowed = 1.6 * limit * ratio(formant).powi(2).max(1.0);
        let corner = sharpest_corner(&output);
        assert!(corner < allowed, "pitch {pitch}: corner {corner}, input has {limit}");
    }
}

#[test]
fn the_first_word_does_not_burst() {
    for start in [0, 3_000, 9_999] {
        let mut input = vec![0.0; start];
        input.extend(vowel(RATE, 0.5, VOWELS[0], |_| 115.0));
        let mut output = input.clone();
        pitch_chain(RATE, 3.0, 0.0).process(&mut output);
        let peak = |audio: &[f32]| audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let onset = start..start + 4_800;
        assert!(peak(&output[onset]) < 1.4 * peak(&input), "starting at {start}");
    }
}

#[test]
fn noise_stays_noise() {
    let mut random = common::Random(5);
    let input: Vec<f32> = (0..48_000).map(|_| 0.1 * random.white()).collect();
    let output = shift(&input, RATE, 12.0, 0.0);
    for hz in [100.0, 160.0, 250.0, 400.0] {
        let tone = periodicity(&output, RATE / hz);
        assert!(tone < 0.1, "noise repeats at {hz} Hz: {tone}");
    }
    let level = db(rms(&output)) - db(rms(&input));
    assert!(level.abs() < 1.0, "noise level changed by {level} dB");
}
