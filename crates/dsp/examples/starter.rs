//! Writes every starter sound to a folder.
//!
//! ```text
//! cargo run --release --example starter -- some/folder
//! ```

#[path = "../tests/common/wav.rs"]
mod wav;

use std::error::Error;
use std::path::PathBuf;

use yapdeck_dsp::starter_sounds;

const RATE: u32 = 48_000;

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(std::env::args().nth(1).ok_or("usage: starter <folder>")?);
    std::fs::create_dir_all(&folder)?;
    for sound in starter_sounds() {
        let samples = (sound.render)(RATE as f32);
        let wav = wav::Wav { sample_rate: RATE, channels: 1, samples };
        wav::write(folder.join(format!("{}.wav", sound.id)), &wav)?;
    }
    Ok(())
}
