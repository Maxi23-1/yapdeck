//! A whole deck in another light: Nightcore, underwater, or whatever effects the user puts together.

use crate::{
    fx::{config, Pair},
    Frame,
};
use yapdeck_dsp::{clip_presets, EffectConfig};

/// Making one takes memory and time, so it is made before it is handed to the decks.
pub struct Look {
    /// The ready-made one it is, if any.
    pub id: Option<String>,
    /// The tempo and the pitch it wants, 1 and 0 if it does not care.
    pub speed: f64,
    pub semitones: f32,
    effects: Option<Pair>,
    /// Frames by which its effects answer late.
    pub lag: usize,
    /// It plays every beat backwards.
    turns_beats: bool,
}

impl Look {
    /// One of the ready-made edits for clips.
    pub fn preset(id: &str) -> Option<Self> {
        let edit = &clip_presets().iter().find(|preset| preset.id == id)?.edit;
        let mut effects = edit.effects.clone();
        if edit.reverse {
            // A song that plays has no end to begin from, but each of its beats has.
            effects.insert(0, config("backwards", true, &[("chunk", 500.0)]));
        }
        Some(Self {
            id: Some(id.to_owned()),
            speed: f64::from(edit.speed).clamp(0.25, 4.0),
            semitones: edit.pitch.clamp(-12.0, 12.0),
            turns_beats: edit.reverse,
            ..Self::own(&effects)
        })
    }

    /// Effects that somebody put together.
    pub fn own(effects: &[EffectConfig]) -> Self {
        let any = effects.iter().any(|effect| effect.enabled);
        let effects = any.then(|| Pair::new(effects));
        Self {
            id: None,
            speed: 1.0,
            semitones: 0.0,
            lag: effects.as_ref().map_or(0, Pair::latency),
            effects,
            turns_beats: false,
        }
    }

    /// The pitch goes along with the speed, like on a record.
    pub fn is_record(&self) -> bool {
        let along = 12.0 * self.speed.log2() as f32;
        self.speed != 1.0 && (along - self.semitones).abs() < 0.06
    }

    pub fn has_effects(&self) -> bool {
        self.effects.is_some()
    }

    /// `pace` is beats a second.
    pub fn process(&mut self, audio: &mut [Frame], pace: f64) {
        let Some(effects) = &mut self.effects else {
            return;
        };
        if self.turns_beats {
            effects.set(0, "chunk", (1000.0 / pace) as f32);
        }
        effects.process(audio);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_made_look_works_live() {
        for preset in clip_presets() {
            let mut look = Look::preset(&preset.id).unwrap();
            // It can be made up for by reading ahead.
            assert!(look.lag < 4800, "{}: {}", preset.id, look.lag);
            let mut peak = 0.0f32;
            for block in 0..400 {
                let mut audio: [Frame; 128] = std::array::from_fn(|n| {
                    let at = (block * 128 + n) as f32 / 48_000.0;
                    [(at * 330.0 * std::f32::consts::TAU).sin() * 0.4; 2]
                });
                look.process(&mut audio, 2.0);
                peak = audio.iter().flatten().fold(peak, |a, x| a.max(x.abs()));
            }
            assert!((0.02..=1.0).contains(&peak), "{}: {peak}", preset.id);
        }
        assert!(Look::preset("no such thing").is_none());
        assert!(Look::preset("nightcore").unwrap().is_record());
        assert!(Look::preset("slowed-reverb").unwrap().is_record());
        assert!(!Look::preset("demon").unwrap().is_record());
        assert!(!Look::own(&[]).has_effects());
    }
}
