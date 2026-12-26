//! Applies a preset to a WAV file.
//!
//! ```text
//! cargo run --release --example render -- in.wav helium out.wav
//! cargo run --release --example render -- in.wav clip:nightcore out.wav
//! cargo run --release --example render -- in.wav '[{"kind":"pitch","params":{"pitch":-5}}]' out.wav
//! ```

#[path = "../tests/common/wav.rs"]
mod wav;

use std::error::Error;

use yapdeck_dsp::{clip_presets, render_clip, voice_presets, ClipEdit, EffectConfig};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, preset, output] = args.as_slice() else {
        return Err(
            "usage: render <in.wav> <preset id | clip:<id> | effects as JSON> <out.wav>".into()
        );
    };
    let edit = find_edit(preset)?;
    let mut audio = wav::read(input)?;
    audio.samples = render_clip(&audio.samples, audio.channels, audio.sample_rate as f32, &edit);
    wav::write(output, &audio)?;
    Ok(())
}

fn find_edit(preset: &str) -> Result<ClipEdit, Box<dyn Error>> {
    if let Some(id) = preset.strip_prefix("clip:") {
        let found = clip_presets().iter().find(|p| p.id == id);
        return Ok(found.ok_or("no clip preset with that id")?.edit.clone());
    }
    let effects: Vec<EffectConfig> = if preset.starts_with('[') {
        serde_json::from_str(preset)?
    } else {
        let found = voice_presets().iter().find(|p| p.id == preset);
        found.ok_or("no voice preset with that id")?.chain.clone()
    };
    Ok(ClipEdit { effects, ..ClipEdit::default() })
}
