//! Decoding, measuring and editing files. Everything here is slow: call it off the main thread.

use crate::error::{AppError, Result};
use std::path::Path;
use yapdeck_dsp::{render_clip, ClipEdit};
use yapdeck_engine::{analyse, bars, decode_all, write_wav, Analysis, Decoder, RATE};

/// Longest sound that can be added, in seconds.
pub const LONGEST: f32 = 30.0 * 60.0;
/// Encoders pad files, so one of exactly the limit may decode to a little more.
const SLACK: f32 = 1.0;

fn unreadable(error: impl std::fmt::Display) -> AppError {
    AppError::unsupported(error)
}

/// Interleaved 48 kHz stereo.
pub fn decode(path: &Path) -> Result<Vec<f32>> {
    let too_long = |seconds: f32| seconds > LONGEST + SLACK;
    let known = Decoder::open(path).map_err(unreadable)?.duration();
    let samples = if known.is_some_and(too_long) {
        None
    } else {
        Some(decode_all(path, LONGEST + 2.0 * SLACK).map_err(unreadable)?)
    };
    samples
        .filter(|samples| !too_long(samples.len() as f32 / 2.0 / RATE as f32))
        .ok_or_else(|| AppError::unsupported("longer than 30 minutes"))
}

/// Checks that a file can be played, and measures it.
pub fn examine(path: &Path) -> Result<Analysis> {
    Ok(analyse(&decode(path)?))
}

/// An edited copy of a file, as interleaved 48 kHz stereo.
pub fn edited(from: &Path, edit: &ClipEdit) -> Result<Vec<f32>> {
    let samples = render_clip(&decode(from)?, 2, RATE as f32, edit);
    if samples.is_empty() {
        return Err(AppError::unsupported("nothing is left after the edit"));
    }
    Ok(samples)
}

/// Writes an edited copy of `from` to `to`.
pub fn render(from: &Path, edit: &ClipEdit, to: &Path) -> Result<Analysis> {
    let samples = edited(from, edit)?;
    write_wav(to, &samples)?;
    Ok(analyse(&samples))
}

/// Duration and `count` peaks from 0 to 1, without holding the whole file in memory.
pub fn waveform(path: &Path, count: usize) -> Result<(f32, Vec<f32>)> {
    /// Frames summed up into one stereo pair of the overview.
    const STEP: usize = RATE as usize / 1000;
    let mut decoder = Decoder::open(path).map_err(unreadable)?;
    let mut samples = Vec::new();
    let mut overview: Vec<f32> = Vec::new();
    let mut frames = 0;
    let summarise = |samples: &[f32], overview: &mut Vec<f32>| {
        let peak = samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        overview.extend([peak, peak]);
    };
    while decoder.next(&mut samples).map_err(unreadable)? {
        let whole = samples.len() / (STEP * 2) * (STEP * 2);
        for step in samples[..whole].as_chunks::<{ STEP * 2 }>().0 {
            summarise(step, &mut overview);
        }
        frames += whole / 2;
        samples.drain(..whole);
    }
    if !samples.is_empty() {
        summarise(&samples, &mut overview);
        frames += samples.len() / 2;
    }
    Ok((frames as f32 / RATE as f32, bars(&overview, count)))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct File(std::path::PathBuf);

    impl File {
        fn new() -> Self {
            let name = format!("yapdeck-test-{}.wav", crate::util::new_id());
            Self(std::env::temp_dir().join(name))
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn waveform_matches_the_audio() {
        let file = File::new();
        let half = RATE as usize;
        let mut samples = vec![0.25; half];
        samples.extend(vec![1.0; half]);
        write_wav(&file.0, &samples).unwrap();
        let (duration, peaks) = waveform(&file.0, 4).unwrap();
        assert!((duration - 1.0).abs() < 1e-3);
        let expected = [0.25, 0.25, 1.0, 1.0];
        assert_eq!(peaks.len(), 4);
        assert!(peaks
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-3));

        // More detail than there is still covers the whole sound.
        let (_, peaks) = waveform(&file.0, 48_000).unwrap();
        assert!(peaks[0] < 0.3 && peaks[peaks.len() - 1] > 0.9);
    }

    #[test]
    fn edits_are_rendered_and_measured() {
        let (from, to) = (File::new(), File::new());
        write_wav(&from.0, &vec![0.5; RATE as usize * 2]).unwrap();
        let edit = ClipEdit {
            end: Some(0.5),
            ..ClipEdit::default()
        };
        let analysis = render(&from.0, &edit, &to.0).unwrap();
        assert!((analysis.duration - 0.5).abs() < 0.01);
        assert!((examine(&to.0).unwrap().duration - 0.5).abs() < 0.01);
    }

    #[test]
    fn text_is_not_audio() {
        let file = File::new();
        std::fs::write(&file.0, "not a sound").unwrap();
        assert_eq!(examine(&file.0).unwrap_err().kind, "unsupported");
        assert_eq!(
            examine(Path::new("missing")).unwrap_err().kind,
            "unsupported"
        );
    }
}
