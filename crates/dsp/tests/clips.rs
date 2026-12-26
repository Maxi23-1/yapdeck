//! Offline clip rendering: lengths, pitch, stereo, tails and the quality of time-stretching.

mod common;
#[path = "common/measure.rs"]
mod measure;

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use common::{db, loudness, rms, speech, vowel, VOWELS};
use measure::fundamental;
use yapdeck_dsp::{clip_presets, render_clip, starter_sounds, ClipEdit, EffectConfig};

const RATE: f32 = 48_000.0;

fn sine(hz: f32, seconds: f32) -> Vec<f32> {
    (0..(RATE * seconds) as usize).map(|i| 0.3 * (TAU * hz * i as f32 / RATE).sin()).collect()
}

fn effect(kind: &str, params: &[(&str, f32)]) -> EffectConfig {
    let params: BTreeMap<_, _> = params.iter().map(|&(id, v)| (id.to_string(), v)).collect();
    EffectConfig { kind: kind.into(), enabled: true, params }
}

/// Power that a sine at `hz` cannot explain, relative to the signal.
fn residue_db(audio: &[f32], hz: f32) -> f32 {
    let (mut s, mut c) = (0.0f64, 0.0f64);
    let step = f64::from(TAU * hz / RATE);
    for (i, &x) in audio.iter().enumerate() {
        s += f64::from(x) * (step * i as f64).sin();
        c += f64::from(x) * (step * i as f64).cos();
    }
    let scale = 2.0 / audio.len() as f64;
    let (s, c) = (s * scale, c * scale);
    let error: Vec<f32> = audio
        .iter()
        .enumerate()
        .map(|(i, &x)| x - (s * (step * i as f64).sin() + c * (step * i as f64).cos()) as f32)
        .collect();
    db(rms(&error)) - db(rms(audio))
}

#[test]
fn an_empty_edit_returns_the_input() {
    let input = speech(RATE, 0.3);
    assert!(ClipEdit::default().is_noop());
    assert!(render_clip(&input, 1, RATE, &ClipEdit::default()) == input);
    let reversed = ClipEdit { reverse: true, ..ClipEdit::default() };
    assert!(!reversed.is_noop());
    let twice = render_clip(&render_clip(&input, 1, RATE, &reversed), 1, RATE, &reversed);
    assert!(twice == input);
}

#[test]
fn odd_inputs_are_handled() {
    let edit = ClipEdit {
        speed: 1.3,
        pitch: 4.0,
        effects: vec![effect("reverb", &[])],
        ..ClipEdit::default()
    };
    for input in [vec![], vec![0.5], vec![0.1; 7], vec![f32::NAN; 3000]] {
        for channels in [1, 2, 6] {
            let output = render_clip(&input, channels, RATE, &edit);
            assert_eq!(output.len() % channels, 0);
            assert!(output.iter().all(|x| x.is_finite()));
        }
    }
    let backwards = ClipEdit { start: 5.0, end: Some(1.0), ..ClipEdit::default() };
    assert!(render_clip(&sine(200.0, 2.0), 1, RATE, &backwards).is_empty());
}

#[test]
fn speed_changes_length_but_not_pitch_and_the_other_way_round() {
    let input = sine(440.0, 2.0);
    for (speed, pitch) in [
        (0.5, 0.0),
        (0.8, 0.0),
        (1.5, 0.0),
        (2.0, 0.0),
        (1.0, -12.0),
        (1.0, -3.0),
        (1.0, 7.0),
        (1.25, -5.0),
        (1.5, 7.02),
    ] {
        let edit = ClipEdit { speed, pitch, ..ClipEdit::default() };
        let output = render_clip(&input, 1, RATE, &edit);
        let expected_length = input.len() as f32 / speed;
        assert!((output.len() as f32 - expected_length).abs() <= 1.0, "{speed}x, {pitch} st");
        let middle = &output[output.len() / 4..3 * output.len() / 4];
        let hz = 440.0 * 2f32.powf(pitch / 12.0);
        let error = 1200.0 * (fundamental(&middle[..20_000], RATE, hz) / hz).log2();
        assert!(error.abs() < 2.0, "{speed}x, {pitch} st: {error} cents");
        let residue = residue_db(middle, hz);
        assert!(residue < -38.0, "{speed}x, {pitch} st: residue {residue} dB");
        let level = db(rms(middle)) - db(rms(&input));
        assert!(level.abs() < 0.5, "{speed}x, {pitch} st: level {level} dB");
    }
}

#[test]
fn attacks_stay_sharp_when_slowed_down() {
    // Clicks followed by a short ring, every 300 ms.
    let input: Vec<f32> = (0..(RATE * 3.0) as usize)
        .map(|i| {
            let t = (i as f32 / RATE) % 0.3;
            0.7 * (-t / 0.02).exp() * (TAU * 1_800.0 * t).sin()
        })
        .collect();
    let edit = ClipEdit { speed: 0.7, ..ClipEdit::default() };
    let output = render_clip(&input, 1, RATE, &edit);
    let crest = |audio: &[f32]| {
        let peak = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        db(peak) - db(rms(audio))
    };
    let (before, after) = (crest(&input), crest(&output));
    assert!(after > before - 2.0, "crest factor fell from {before} to {after} dB");
    // Energy just before a hit is what a smeared attack leaks.
    let hit = (0.9 / 0.7 * RATE) as usize;
    let leak = db(rms(&output[hit - 1_440..hit - 240])) - db(rms(&output[hit..hit + 1_200]));
    assert!(leak < -14.0, "pre-echo at {leak} dB");
}

#[test]
fn stereo_stays_in_place() {
    let left = vowel(RATE, 1.5, VOWELS[0], |_| 130.0);
    let stereo: Vec<f32> = left.iter().flat_map(|&x| [x, 0.4 * x]).collect();
    let edit = ClipEdit { speed: 0.8, pitch: 3.0, ..ClipEdit::default() };
    let output = render_clip(&stereo, 2, RATE, &edit);
    let (l, r): (Vec<f32>, Vec<f32>) = output.as_chunks().0.iter().map(|&[l, r]| (l, r)).unzip();
    let error: Vec<f32> = l.iter().zip(&r).map(|(l, r)| r - 0.4 * l).collect();
    assert!(db(rms(&error)) - db(rms(&r)) < -50.0);
}

#[test]
fn trims_and_fades() {
    let input = vec![0.5; (RATE * 3.0) as usize];
    let edit =
        ClipEdit { start: 0.5, end: Some(2.5), fade_in: 0.2, fade_out: 0.5, ..ClipEdit::default() };
    let output = render_clip(&input, 1, RATE, &edit);
    assert_eq!(output.len(), (RATE * 2.0) as usize);
    assert!(output[0].abs() < 1e-6 && output[output.len() - 1].abs() < 1e-3);
    assert!((output[(0.1 * RATE) as usize] - 0.25).abs() < 0.01);
    assert_eq!(output[(RATE * 1.0) as usize], 0.5);
}

#[test]
fn tails_are_kept_and_then_cut() {
    let input = speech(RATE, 1.0);
    let render = |effects: Vec<EffectConfig>| {
        render_clip(&input, 1, RATE, &ClipEdit { effects, ..ClipEdit::default() }).len() as f32
            / RATE
    };
    let reverb = render(vec![effect("reverb", &[("decay", 3.0), ("mix", 50.0)])]);
    assert!((1.8..4.5).contains(&reverb), "{reverb} s");
    let echo = render(vec![effect("echo", &[("time", 500.0), ("feedback", 50.0)])]);
    assert!((2.0..7.0).contains(&echo), "{echo} s");
    let dry = render(vec![effect("eq", &[("bass", 6.0)])]);
    assert!((1.0..1.1).contains(&dry), "{dry} s");
}

#[test]
fn clip_presets_render_music_and_speech_safely() {
    let sting = starter_sounds().iter().find(|s| s.id == "dramatic-sting").unwrap();
    let inputs = [speech(RATE, 1.5), (sting.render)(RATE)[..72_000].to_vec()];
    std::thread::scope(|scope| {
        for input in &inputs {
            scope.spawn(move || {
                for preset in clip_presets() {
                    let output = render_clip(input, 1, RATE, &preset.edit);
                    let peak = output.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                    assert!(output.iter().all(|x| x.is_finite()) && peak <= 1.0, "{}", preset.id);
                    let change = loudness(&output, RATE) - loudness(input, RATE);
                    println!("{:18} {change:+.1} dB, peak {peak:.2}", preset.id);
                    assert!((-9.0..13.0).contains(&change), "{}: {change} dB", preset.id);
                    assert!(loudness(&output, RATE) < -7.0, "{} is too loud", preset.id);
                }
            });
        }
    });
}
