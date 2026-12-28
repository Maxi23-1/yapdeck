//! Which key a song is in: how often each note is heard, against what is usual in each key.

use crate::{
    hear::{between, Heard, FINE, PITCHES},
    key::Key,
};
use std::f32::consts::{PI, TAU};

pub type Chroma = [f32; 12];

/// Measured on electronic music by A. Faraldo (2017), and by I. Sha'ath for libKeyFinder on popular
/// music. Major and minor, from the tonic up.
const USUAL: [[Chroma; 2]; 2] = [
    [
        [
            1.0, 0.1573, 0.42, 0.157, 0.5296, 0.3669, 0.1632, 0.7711, 0.1676, 0.3827, 0.2113,
            0.2965,
        ],
        [
            1.0, 0.233, 0.3615, 0.3905, 0.2925, 0.3777, 0.1961, 0.7425, 0.2701, 0.2161, 0.4228,
            0.2272,
        ],
    ],
    [
        [
            7.239, 3.5035, 3.5845, 2.8451, 5.819, 4.5587, 2.4478, 6.9947, 3.3911, 4.5561, 4.0739,
            4.4593,
        ],
        [
            7.0026, 3.1436, 4.359, 5.4042, 3.6723, 4.0897, 3.9079, 6.1996, 3.6342, 2.8724, 5.3547,
            3.8324,
        ],
    ],
];

/// How far the notes are from 440 Hz, in cents.
pub fn tuning(heard: &Heard) -> f32 {
    if heard.tuning.norm() < 1e-6 {
        return 0.0;
    }
    heard.tuning.arg() / TAU * 100.0
}

/// Turns the fine pitch classes of a row into notes.
fn fold(row: &[f32], cents: f32) -> Chroma {
    let mut notes = [0.0; 12];
    for (n, value) in row.iter().enumerate() {
        let place = n as f32 / FINE as f32 - cents / 100.0;
        let off = place - place.round();
        let weight = (1.0 - 2.0 * off.abs()).max(0.0) * (PI * off).cos().powi(2);
        notes[place.round().rem_euclid(12.0) as usize % 12] += value * weight;
    }
    notes
}

fn size(notes: &Chroma) -> f32 {
    notes.iter().map(|x| x * x).sum::<f32>().sqrt()
}

/// The notes between two moments. Loud moments count more, but not much.
pub fn notes_between(heard: &Heard, cents: f32, from: f64, to: f64) -> Chroma {
    let count = heard.notes.len() / PITCHES;
    let mut sum = [0.0; 12];
    for row in between(from, to, heard.notes_step, count) {
        let notes = fold(&heard.notes[row * PITCHES..][..PITCHES], cents);
        let scale = size(&notes).powf(-0.7);
        if scale.is_finite() {
            sum.iter_mut()
                .zip(&notes)
                .for_each(|(sum, x)| *sum += x * scale);
        }
    }
    sum
}

/// The key, and how sure that is.
pub fn find(heard: &Heard, cents: f32) -> (Option<Key>, f32) {
    let notes = notes_between(heard, cents, 0.0, heard.duration);
    if size(&notes) <= 0.0 {
        return (None, 0.0);
    }
    let mut fits: Vec<(f32, Key)> = (0..24)
        .map(|n| {
            let key = Key {
                tonic: n % 12,
                minor: n >= 12,
            };
            let fit = USUAL
                .iter()
                .map(|set| alike(&notes, &set[usize::from(key.minor)], key.tonic));
            (fit.sum::<f32>() / USUAL.len() as f32, key)
        })
        .collect();
    fits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, key) = fits[0];
    // Speech and noise have no key.
    if best < 0.35 {
        return (None, 0.0);
    }
    // A neighbour that fits as well does no harm, another key does. Measured with songs of known
    // keys, how well it fits says more than how far it is ahead.
    let other = fits.iter().find(|(_, other)| !key.fits(*other));
    let ahead = best - other.map_or(0.0, |fit| fit.0);
    let sure = 0.7 * ((best - 0.45) / 0.5).clamp(0.0, 1.0) + 0.3 * (ahead / 0.5).clamp(0.0, 1.0);
    // A few seconds are not enough to tell.
    let enough = (heard.duration as f32 / 30.0).min(1.0);
    (Some(key), sure * enough)
}

/// Pearson's correlation with a profile that begins at `tonic`.
fn alike(notes: &Chroma, usual: &Chroma, tonic: u8) -> f32 {
    let mean = |values: &Chroma| values.iter().sum::<f32>() / 12.0;
    let (a, b) = (mean(notes), mean(usual));
    let [mut both, mut left, mut right] = [0.0f32; 3];
    for (n, x) in notes.iter().enumerate() {
        let (x, y) = (x - a, usual[(n + 12 - usize::from(tonic)) % 12] - b);
        both += x * y;
        left += x * x;
        right += y * y;
    }
    both / (left * right).sqrt().max(1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_a_bit_too_high_is_still_the_same_note() {
        let mut row = [0.0; PITCHES];
        // An A that is 40 cents sharp.
        row[9 * FINE + 2] = 1.0;
        assert!(fold(&row, 40.0)[9] > 0.99);
        assert!(fold(&row, 0.0)[9] < 0.1);
    }

    #[test]
    fn profiles_turn_with_the_tonic() {
        let notes: Chroma = std::array::from_fn(|n| USUAL[0][1][(n + 12 - 4) % 12]);
        assert!(alike(&notes, &USUAL[0][1], 4) > 0.999);
        assert!(alike(&notes, &USUAL[0][1], 5) < 0.8);
    }
}
