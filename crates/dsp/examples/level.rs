//! Prints how much louder or quieter each voice preset is than the untouched voice.
//!
//! Use it to choose the final `gain` of a new preset. Pass speech recordings as arguments;
//! without any, a synthetic voice is used.
//!
//! ```text
//! cargo run --release --example level -- speech.wav
//! ```

#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/common/wav.rs"]
mod wav;

use std::error::Error;

use common::{loudness, speech};
use yapdeck_dsp::{voice_presets, Chain, VoicePreset};

fn main() -> Result<(), Box<dyn Error>> {
    let mut voices = Vec::new();
    for path in std::env::args().skip(1) {
        let file = wav::read(path)?;
        let mono: Vec<f32> = file.samples.iter().step_by(file.channels).copied().collect();
        voices.push((mono, file.sample_rate as f32));
    }
    if voices.is_empty() {
        voices.push((speech(48_000.0, 6.0), 48_000.0));
    }
    let changes = std::thread::scope(|scope| {
        let voices = &voices;
        let jobs: Vec<_> = voice_presets()
            .chunks(voice_presets().len().div_ceil(8))
            .map(|presets| {
                scope.spawn(move || {
                    presets.iter().map(|preset| level_changes(preset, voices)).collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|job| job.join().expect("no panics")).collect::<Vec<_>>()
    });
    for (preset, changes) in voice_presets().iter().zip(changes) {
        let mean = changes.iter().sum::<f32>() / changes.len() as f32;
        let each: Vec<String> = changes.iter().map(|c| format!("{c:+.1}")).collect();
        println!("{:24} {mean:+5.1} dB  ({})", preset.id, each.join(", "));
    }
    Ok(())
}

fn level_changes(preset: &VoicePreset, voices: &[(Vec<f32>, f32)]) -> Vec<f32> {
    let change = |(voice, rate): &(Vec<f32>, f32)| {
        let mut audio = voice.clone();
        Chain::new(*rate, &preset.chain).process(&mut audio);
        loudness(&audio, *rate) - loudness(voice, *rate)
    };
    voices.iter().map(change).collect()
}
