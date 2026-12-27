//! What happens in every single beat, for putting two songs together.

use crate::{
    hear::{between, hear, Look, PACE, SHADES},
    tone::{notes_between, Chroma},
    Frame, Song,
};

/// Steps in a beat of [`Beat::hits`], so that both straight and swung music fall on them.
pub const BEAT_STEPS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beat {
    /// How strong each note is, from C to B. The strongest beats of the song have a length of 1.
    pub notes: Chroma,
    /// K-weighted, in dB.
    pub loud: f32,
    /// Below 220 Hz, up to 1760 Hz and above, as `ln(1 + 1000 x)` against the loudest moments.
    pub bands: [f32; 3],
    /// How hard something is hit, 0 to 1: kick drum, snare drum and cymbals.
    pub hits: [[f32; BEAT_STEPS]; 3],
}

/// One for each beat of the song, which lasts until the next one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub beats: Vec<Beat>,
}

/// Listens to every beat of a song. The sound may also be a single part of it, like the drums.
pub fn detail(song: &Song, frames: i64, read: impl Fn(i64, &mut [Frame])) -> Detail {
    if song.beats.is_empty() {
        return Detail::default();
    }
    let heard = hear(frames, Look::SHORT, &read);
    let step = 1.0 / PACE as f64;
    let low = heard.bands.partition_point(|hertz| *hertz < 220.0);
    let high = heard.bands.partition_point(|hertz| *hertz < 1760.0);
    let curves = [&heard.rise.low, &heard.rise.middle, &heard.rise.high];
    let scales = curves.map(|curve| {
        let mut sorted = curve.clone();
        sorted.sort_by(f32::total_cmp);
        1.0 / sorted
            .get(sorted.len() * 99 / 100)
            .copied()
            .unwrap_or(1.0)
            .max(0.05)
    });
    let last = song.beats.len() - 1;
    let end = f64::from(song.beats[last]) + 60.0 / f64::from(song.bpm.max(20.0));
    let times: Vec<f64> = song
        .beats
        .iter()
        .map(|time| f64::from(*time))
        .chain([end])
        .collect();
    let mut beats: Vec<Beat> = times
        .windows(2)
        .map(|pair| {
            let (from, length) = (pair[0], pair[1] - pair[0]);
            let range = between(from, pair[1], step, heard.power.len());
            let count = range.len().max(1) as f32;
            let power = heard.power[range].iter().sum::<f32>() / count;
            let colour = heard.colour_between(from, pair[1]);
            let level = |bands: &[f32]| bands.iter().sum::<f32>() / bands.len() as f32 / SHADES;
            let hits = std::array::from_fn(|kind| {
                std::array::from_fn(|n| {
                    // Each step reaches half way to its neighbours.
                    let at = |n: f64| from + (n - 0.5) * length / BEAT_STEPS as f64;
                    let range = between(at(n as f64), at(n as f64 + 1.0), step, curves[kind].len());
                    let most = curves[kind][range].iter().copied().fold(0.0, f32::max);
                    (most * scales[kind]).min(1.0)
                })
            });
            Beat {
                notes: notes_between(&heard, song.tuning, from, pair[1]),
                loud: 10.0 * (power + 1e-9).log10() - 0.691,
                bands: [
                    level(&colour[..low]),
                    level(&colour[low..high]),
                    level(&colour[high..]),
                ],
                hits,
            }
        })
        .collect();
    let size = |notes: &Chroma| notes.iter().map(|x| x * x).sum::<f32>().sqrt();
    let most = beats
        .iter()
        .map(|beat| size(&beat.notes))
        .fold(1e-9, f32::max);
    for beat in &mut beats {
        beat.notes.iter_mut().for_each(|x| *x /= most);
    }
    Detail { beats }
}
