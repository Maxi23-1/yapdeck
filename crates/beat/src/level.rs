//! How loud a song is, and the picture of its wave.

use crate::hear::{Heard, PACE};

/// What a song without any sound gets, in LUFS.
const SILENCE: f32 = -70.0;

/// Integrated loudness (BS.1770): quiet passages do not count.
pub fn loudness(power: &[f32]) -> f32 {
    let steps: Vec<f64> = power
        .chunks(PACE / 10)
        .map(|part| part.iter().map(|x| f64::from(*x)).sum::<f64>() / part.len() as f64)
        .collect();
    let blocks: Vec<f64> = if steps.len() < 4 {
        vec![steps.iter().sum::<f64>() / steps.len().max(1) as f64]
    } else {
        steps
            .windows(4)
            .map(|part| part.iter().sum::<f64>() / 4.0)
            .collect()
    };
    let mean = |floor: f64| {
        let loud = blocks.iter().filter(|power| **power > floor);
        loud.clone().sum::<f64>() / loud.count().max(1) as f64
    };
    let floor = 10f64.powf((f64::from(SILENCE) + 0.691) / 10.0);
    let level = mean((mean(floor) * 0.1).max(floor));
    if level <= floor {
        return SILENCE;
    }
    (10.0 * level.log10() - 0.691) as f32
}

/// Where there is something to hear, in seconds.
pub fn bounds(heard: &Heard) -> (f64, f64) {
    let most = heard.power.iter().copied().fold(0.0, f32::max);
    // 60 dB below the loudest moment, and never less than what nobody hears.
    let floor = (most * 1e-6).max(1e-8);
    let is_heard = |power: &f32| *power > floor;
    let time = |step: usize| (step as f64 / PACE as f64).min(heard.duration);
    match (
        heard.power.iter().position(is_heard),
        heard.power.iter().rposition(is_heard),
    ) {
        (Some(first), Some(last)) => (time(first), time(last + 1)),
        _ => (0.0, heard.duration),
    }
}

/// Three bytes for each column. Every song fills the picture, and its quiet parts stay small.
pub fn picture(wave: &[[f32; 3]]) -> Vec<u8> {
    if wave.is_empty() {
        return Vec::new();
    }
    let loud = |band: usize| {
        let mut levels: Vec<f32> = wave.iter().map(|column| column[band]).collect();
        let place = (levels.len() - 1) * 995 / 1000;
        *levels.select_nth_unstable_by(place, f32::total_cmp).1
    };
    let tops = [loud(0), loud(1), loud(2)];
    let most = tops.iter().copied().fold(0.03, f32::max);
    // High sounds are small and would hardly be seen, but a band with next to nothing in it stays so.
    let scale = tops.map(|top| 1.0 / top.max(most * 0.15));
    wave.iter()
        .flat_map(|column| {
            [0, 1, 2].map(|band| ((column[band] * scale[band]).powf(0.8) * 255.0).min(255.0) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_passages_do_not_count() {
        let mut power = vec![0.1; 1000];
        let loud = loudness(&power);
        assert!((loud - (10.0 * 0.1f32.log10() - 0.691)).abs() < 0.01);
        power.extend(vec![1e-6; 3000]);
        assert!((loudness(&power) - loud).abs() < 0.2);
        assert_eq!(loudness(&[]), SILENCE);
        assert_eq!(loudness(&[0.0; 500]), SILENCE);
    }

    #[test]
    fn the_picture_is_full_and_shows_what_is_quiet() {
        let mut wave = vec![[0.8, 0.5, 0.1]; 500];
        wave.extend(vec![[0.08, 0.05, 0.01]; 500]);
        let bytes = picture(&wave);
        assert_eq!(bytes[..3], [255, 255, 220]);
        assert!(
            bytes[1500..].iter().all(|byte| (20..60).contains(byte)),
            "{:?}",
            &bytes[1500..1503]
        );
        assert!(picture(&[[0.0; 3]; 10]).iter().all(|byte| *byte == 0));
    }
}
