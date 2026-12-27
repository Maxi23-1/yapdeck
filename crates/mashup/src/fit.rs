//! How well two songs go together: in tempo, in harmony and in groove.

use crate::{
    study::Notes,
    view::{correlation, View},
};

/// Furthest that a song may be tuned up or down, in semitones.
pub const MOST_SHIFT: i32 = 6;

/// How much each distance between a sung note and one of the chord hurts.
const HURTS: [f32; 12] = [0.0, 1.0, 0.15, 0.0, 0.0, 0.0, 0.4, 0.0, 0.0, 0.0, 0.15, 1.0];

fn turned(notes: &Notes, by: i32) -> Notes {
    std::array::from_fn(|n| notes[(n as i32 - by).rem_euclid(12) as usize])
}

/// Sung notes that rub against the chord, 0 to about 1.
fn clash(voice: &Notes, chord: &Notes) -> f32 {
    let sum: f32 = voice.iter().sum();
    let top = chord.iter().copied().fold(0.0, f32::max);
    if sum <= 0.0 || top <= 0.0 {
        return 0.0;
    }
    let mut total = 0.0;
    for (i, voice) in voice.iter().enumerate() {
        // A sung note that is in the chord too may have neighbours there.
        let own = 1.0 - chord[i] / top;
        for (j, chord) in chord.iter().enumerate() {
            total += voice / sum * HURTS[(12 + i - j) % 12] * chord / top * own;
        }
    }
    total
}

/// One bar of a voice over one bar of music.
#[derive(Clone, Copy, Default)]
struct Pair {
    clash: f32,
    like: f32,
}

/// The harmony of every bar of one song's melody over every bar of another one's chords.
pub struct Harmony {
    pairs: Vec<Pair>,
    width: usize,
    voice: Vec<Notes>,
    chords: Vec<Notes>,
    /// How much is sung in each bar.
    weight: Vec<f32>,
    /// Speech and rap have no notes to clash.
    spoken: bool,
}

impl Harmony {
    /// `shift` is how many semitones the voice is moved against the music.
    pub fn new(voice: &View, music: &View, shift: i32) -> Self {
        let lead = if voice.details.sings { 0 } else { 2 };
        let sung: Vec<Notes> = voice
            .bars
            .iter()
            .map(|bar| turned(&bar.notes[lead], shift))
            .collect();
        let chords: Vec<Notes> = music
            .bars
            .iter()
            .map(|bar| {
                // Bass and chords are heard as one, whichever is louder.
                let scale = |notes: &Notes| 1.0 / notes.iter().sum::<f32>().max(1e-9);
                let (bass, rest) = (&bar.notes[1], &bar.notes[2]);
                let rest_only = music.details.split && bass.iter().sum::<f32>() <= 0.0;
                let bass_share = if rest_only { 0.0 } else { 0.35 * scale(bass) };
                std::array::from_fn(|n| rest[n] * scale(rest) + bass[n] * bass_share)
            })
            .collect();
        let size: Vec<f32> = sung.iter().map(|notes| notes.iter().sum()).collect();
        let top = size.iter().copied().fold(0.0, f32::max);
        let weight: Vec<f32> = size
            .iter()
            .map(|size| if *size < top * 0.05 { 0.0 } else { *size })
            .collect();
        let pairs = sung
            .iter()
            .flat_map(|voice| {
                chords.iter().map(move |chord| Pair {
                    clash: clash(voice, chord),
                    like: correlation(voice, chord),
                })
            })
            .collect();
        let sharp: f32 = sung
            .iter()
            .zip(&weight)
            .map(|(notes, weight)| {
                let sum: f32 = notes.iter().sum::<f32>().max(1e-9);
                notes.iter().copied().fold(0.0, f32::max) / sum * weight
            })
            .sum::<f32>()
            / weight.iter().sum::<f32>().max(1e-9);
        Self {
            pairs,
            width: chords.len(),
            voice: sung,
            chords,
            weight,
            spoken: voice.details.sings && sharp < 0.2,
        }
    }

    /// 0 is a clash, 0.55 and more is good. 0.5 if nothing is sung.
    pub fn score(&self, voice: usize, music: usize, bars: usize) -> f32 {
        let (mut clash, mut like, mut sum) = (0.0, 0.0, 0.0);
        let (mut sung, mut chord) = ([0.0; 12], [0.0; 12]);
        for n in 0..bars {
            let (Some(weight), true) = (self.weight.get(voice + n), music + n < self.width) else {
                break;
            };
            let pair = self.pairs[(voice + n) * self.width + music + n];
            clash += pair.clash * weight;
            like += pair.like * weight;
            sum += weight;
            for i in 0..12 {
                sung[i] += self.voice[voice + n][i];
                chord[i] += self.chords[music + n][i];
            }
        }
        if sum <= 0.0 {
            return 0.5;
        }
        let whole = correlation(&sung, &chord);
        let part = |x: f32| x.clamp(0.0, 1.0);
        let score = 0.45 * part((0.95 - clash / sum) / 0.65)
            + 0.30 * part((whole + 0.2) / 1.1)
            + 0.25 * part((like / sum + 0.2) / 0.7);
        if self.spoken {
            0.5 + 0.5 * score
        } else {
            score
        }
    }
}

/// How alike two bars of drums are, 0 to 1.
pub fn groove(a: &View, from_a: usize, b: &View, from_b: usize, bars: usize) -> f32 {
    let pattern = |view: &View, from: usize| {
        let mut sum = [0.0f32; 48];
        for bar in view.bars.iter().skip(from).take(bars) {
            for (drum, hits) in bar.hits.iter().enumerate() {
                hits.iter()
                    .enumerate()
                    .for_each(|(at, hit)| sum[drum * 16 + at] += hit);
            }
        }
        for drum in sum.chunks_mut(16) {
            let size = drum.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            drum.iter_mut().for_each(|x| *x /= size);
        }
        sum
    };
    let (a, b) = (pattern(a, from_a), pattern(b, from_b));
    (a.iter().zip(&b).map(|(a, b)| a * b).sum::<f32>() / 3.0).clamp(0.0, 1.0)
}

/// The common tempo of two songs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub bpm: f64,
    /// How the beats of the voice's song are counted.
    pub times: f32,
    /// How far apart the songs are, as the logarithm of their ratio.
    pub apart: f64,
}

/// `music` and `voice` are the tempos of the two songs. When both play their drums at some point,
/// both give in, otherwise the voice does most of it.
pub fn pace(music: f64, voice: f64, both: bool) -> Pace {
    let apart = |times: f32| (f64::from(times) * voice / music).ln();
    let times = [1.0f32, 2.0, 0.5]
        .into_iter()
        .min_by(|a, b| apart(*a).abs().total_cmp(&apart(*b).abs()))
        .unwrap_or(1.0);
    let far = apart(times);
    let (share, most) = if both { (0.5, 0.12) } else { (0.2, 0.08) };
    let mut by = (share * far).clamp(-most, most);
    if (far - by).abs() > 0.16 {
        by = (far - far.signum() * 0.16).clamp(-0.12, 0.12);
    }
    if far.abs() <= 0.16 && by.abs() < 0.015 {
        by = 0.0;
    }
    Pace {
        bpm: music * by.exp(),
        times,
        apart: far,
    }
}

/// How much is lost by changing the pitch of a voice, or only of its music.
pub fn shift_cost(semitones: i32, sings: bool) -> f32 {
    const VOICE: [f32; 7] = [0.0, 0.01, 0.04, 0.10, 0.20, 0.40, 0.80];
    const MUSIC: [f32; 7] = [0.0, 0.01, 0.03, 0.07, 0.13, 0.22, 0.35];
    let costs = if sings { VOICE } else { MUSIC };
    costs[(semitones.unsigned_abs() as usize).min(6)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempos_meet_where_it_hurts_least() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 0.6, "{a} is not {b}");
        near(pace(128.0, 126.0, false).bpm, 128.0);
        let double = pace(140.0, 70.0, false);
        near(double.bpm, 140.0);
        assert_eq!(double.times, 2.0);
        near(pace(120.0, 95.0, false).bpm, 111.5);
        for music in 60..200 {
            for voice in 60..160 {
                let (music, voice) = (f64::from(music), f64::from(voice));
                if !(0.36..2.8).contains(&(music / voice)) {
                    continue;
                }
                let pace = pace(music, voice, false);
                let rate = pace.bpm / (voice * f64::from(pace.times));
                assert!((0.77..1.3).contains(&rate), "{music} {voice}: {rate}");
            }
        }
    }

    #[test]
    fn a_semitone_off_is_a_clash() {
        let chord: Notes = std::array::from_fn(|n| if [0, 4, 7].contains(&n) { 1.0 } else { 0.1 });
        let good = clash(&chord, &chord);
        let bad = clash(&turned(&chord, 1), &chord);
        assert!(bad > good * 3.0, "{good} {bad}");
    }
}
