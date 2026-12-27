//! The controls above the gallery of voices. They change your voice whatever voice is on.

use serde::{Deserialize, Serialize};
use yapdeck_dsp::EffectConfig;

/// How everything is set, in the units of the window. The default changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quick {
    /// Semitones.
    pub pitch: f32,
    pub speed: f32,
    /// From -100, tiny, to 100, giant.
    pub size: f32,
    /// 0 to 100.
    pub echo: f32,
    pub reverse: bool,
    pub invert: bool,
    pub stutter: bool,
    pub dizzy: bool,
}

impl Default for Quick {
    fn default() -> Self {
        Self {
            pitch: 0.0,
            speed: 1.0,
            size: 0.0,
            echo: 0.0,
            reverse: false,
            invert: false,
            stutter: false,
            dizzy: false,
        }
    }
}

/// Formant shift at both ends of the size.
const LARGEST_SHIFT: f32 = 9.0;

impl Quick {
    pub fn is_neutral(&self) -> bool {
        self.effects().iter().all(|effect| !effect.enabled)
    }

    /// Always the same effects in the same order, so that a control finds its own while it moves.
    /// Those with nothing to do are switched off, which takes no time and adds no delay.
    pub fn effects(&self) -> Vec<EffectConfig> {
        let echo = self.echo / 100.0;
        vec![
            effect(
                "pitch",
                self.pitch != 0.0 || self.size != 0.0,
                &[
                    ("pitch", self.pitch),
                    ("formant", -self.size / 100.0 * LARGEST_SHIFT),
                ],
            ),
            effect("tempo", self.speed != 1.0, &[("speed", self.speed)]),
            effect("backwards", self.reverse, &[("chunk", 420.0)]),
            effect(
                "stutter",
                self.stutter,
                &[("rate", 2.2), ("slice", 95.0), ("repeats", 3.0)],
            ),
            effect(
                "vibrato",
                self.dizzy,
                &[("rate", 0.7), ("depth", 2.4), ("wander", 100.0)],
            ),
            effect("invert", self.invert, &[]),
            effect(
                "echo",
                self.echo > 0.0,
                &[
                    ("time", 280.0),
                    ("feedback", 25.0 + 45.0 * echo),
                    ("mix", 12.0 + 48.0 * echo),
                ],
            ),
        ]
    }

    /// Only the effects that do something, to be kept in a voice.
    pub fn active_effects(&self) -> Vec<EffectConfig> {
        let mut effects = self.effects();
        effects.retain(|effect| effect.enabled);
        effects
    }
}

fn effect(kind: &str, enabled: bool, params: &[(&str, f32)]) -> EffectConfig {
    EffectConfig {
        kind: kind.to_owned(),
        enabled,
        params: params
            .iter()
            .map(|&(id, value)| (id.to_owned(), value))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yapdeck_dsp::catalog;

    #[test]
    fn nothing_moved_means_nothing_to_do() {
        assert!(Quick::default().is_neutral());
        assert!(Quick::default().active_effects().is_empty());
        let old: Quick = serde_json::from_str("{}").unwrap();
        assert_eq!(old, Quick::default());
    }

    #[test]
    fn every_control_has_its_own_effect_within_its_range() {
        let all = Quick {
            pitch: 12.0,
            speed: 0.5,
            size: -100.0,
            echo: 100.0,
            reverse: true,
            invert: true,
            stutter: true,
            dizzy: true,
        };
        let effects = all.effects();
        assert!(effects.iter().all(|effect| effect.enabled));
        let kinds = |quick: Quick| quick.effects().into_iter().map(|e| e.kind);
        assert!(kinds(all).eq(kinds(Quick::default())));
        for effect in &effects {
            let mut specs = catalog().iter();
            let spec = specs.find(|spec| spec.kind == effect.kind).unwrap();
            for (id, value) in &effect.params {
                let param = spec.params.iter().find(|param| param.id == id).unwrap();
                assert!((param.min..=param.max).contains(value), "{id} = {value}");
            }
        }
    }
}
