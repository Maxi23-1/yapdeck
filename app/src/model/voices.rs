use super::Quick;
use crate::util::{new_id, Id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use yapdeck_dsp::{voice_presets, EffectConfig, Look, VoicePreset};

const VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    #[serde(default)]
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub about: String,
    pub color: String,
    pub look: Look,
    pub chain: Vec<EffectConfig>,
    #[serde(default)]
    pub custom: bool,
    #[serde(default)]
    pub changed: bool,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub hotkey: Option<String>,
}

impl From<&VoicePreset> for Voice {
    fn from(preset: &VoicePreset) -> Self {
        Self {
            id: preset.id.clone(),
            name: preset.name.clone(),
            category: preset.category.clone(),
            about: preset.about.clone(),
            color: preset.color.clone(),
            look: preset.look.clone(),
            chain: preset.chain.clone(),
            custom: false,
            changed: false,
            favorite: false,
            hotkey: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Mark {
    favorite: bool,
    hotkey: Option<String>,
}

/// `voices.json`. Untouched presets are not in it, so they improve with updates.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceFile {
    version: u32,
    /// Voices the user made, and presets they changed.
    own: Vec<Voice>,
    marks: BTreeMap<Id, Mark>,
    pub on: bool,
    pub current: Option<Id>,
    pub quick: Quick,
}

/// Presets and the user's own voices as one list.
#[derive(Default)]
pub struct VoiceBook {
    pub file: VoiceFile,
}

fn preset(id: &str) -> Option<&'static VoicePreset> {
    voice_presets().iter().find(|preset| preset.id == id)
}

impl VoiceBook {
    pub fn new(mut file: VoiceFile) -> Self {
        file.version = VERSION;
        Self { file }
    }

    /// Presets first, then the user's voices, oldest first.
    pub fn all(&self) -> Vec<Voice> {
        let changed = |id: &str| self.file.own.iter().find(|voice| voice.id == id);
        let presets = voice_presets()
            .iter()
            .map(|preset| match changed(&preset.id) {
                Some(voice) => voice.clone(),
                None => preset.into(),
            });
        let made = self.file.own.iter().filter(|v| preset(&v.id).is_none());
        presets
            .chain(made.cloned())
            .map(|voice| self.marked(voice))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Voice> {
        let own = self.file.own.iter().find(|voice| voice.id == id).cloned();
        own.or_else(|| preset(id).map(Voice::from))
            .map(|voice| self.marked(voice))
    }

    fn marked(&self, mut voice: Voice) -> Voice {
        let is_preset = preset(&voice.id).is_some();
        let is_own = self.file.own.iter().any(|own| own.id == voice.id);
        voice.custom = is_own;
        voice.changed = is_own && is_preset;
        let mark = self.file.marks.get(&voice.id);
        voice.favorite = mark.is_some_and(|mark| mark.favorite);
        voice.hotkey = mark.and_then(|mark| mark.hotkey.clone());
        voice
    }

    /// Creates a voice if the id is empty or unknown, otherwise replaces it.
    pub fn save(&mut self, mut voice: Voice) -> Voice {
        let known = preset(&voice.id).is_some() || self.file.own.iter().any(|v| v.id == voice.id);
        if !known {
            voice.id = new_id();
        }
        self.mark(&voice.id, Some(voice.favorite), Some(voice.hotkey.clone()));
        match self.file.own.iter_mut().find(|own| own.id == voice.id) {
            Some(own) => *own = voice.clone(),
            None => self.file.own.push(voice.clone()),
        }
        self.marked(voice)
    }

    /// Forgets the user's version. True if a preset is left in its place.
    pub fn discard(&mut self, id: &str) -> bool {
        self.file.own.retain(|voice| voice.id != id);
        let remains = preset(id).is_some();
        if !remains {
            self.file.marks.remove(id);
        }
        remains
    }

    pub fn mark(&mut self, id: &str, favorite: Option<bool>, hotkey: Option<Option<String>>) {
        let mark = self.file.marks.entry(id.to_owned()).or_default();
        mark.favorite = favorite.unwrap_or(mark.favorite);
        if let Some(hotkey) = hotkey {
            mark.hotkey = hotkey;
        }
        if !mark.favorite && mark.hotkey.is_none() {
            self.file.marks.remove(id);
        }
    }

    /// The voices of a backup that are not here yet.
    pub fn merge(&mut self, other: VoiceFile) {
        for voice in other.own {
            if !self.file.own.iter().any(|own| own.id == voice.id) {
                self.file.own.push(voice);
            }
        }
        for (id, mark) in other.marks {
            self.file.marks.entry(id).or_insert(mark);
        }
    }

    /// The voice `step` places after the current one, going around at the ends.
    pub fn neighbour(&self, step: isize) -> Option<Id> {
        let all = self.all();
        let current = self.file.current.as_ref();
        let at = match all.iter().position(|voice| Some(&voice.id) == current) {
            Some(at) => (at as isize + step).rem_euclid(all.len() as isize) as usize,
            None => 0,
        };
        all.into_iter().nth(at).map(|voice| voice.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_preset_keeps_its_place_and_can_be_reset() {
        let mut book = VoiceBook::default();
        let count = book.all().len();
        let mut voice = book.all()[1].clone();
        let original = voice.name.clone();
        voice.name = "Mine".into();
        voice.hotkey = Some("F5".into());
        let saved = book.save(voice);
        assert!(saved.custom && saved.changed);
        assert_eq!(book.all().len(), count);
        assert_eq!(book.all()[1].name, "Mine");

        assert!(book.discard(&saved.id));
        let reset = book.get(&saved.id).unwrap();
        assert_eq!(reset.name, original);
        assert!(!reset.custom && !reset.changed);
        assert_eq!(reset.hotkey.as_deref(), Some("F5"));
    }

    #[test]
    fn new_voices_get_an_id_and_disappear_completely() {
        let mut book = VoiceBook::default();
        let mut voice = book.all()[0].clone();
        voice.id.clear();
        let saved = book.save(voice);
        assert!(saved.custom && !saved.changed && !saved.id.is_empty());
        assert_eq!(book.all().last().unwrap().id, saved.id);
        assert!(!book.discard(&saved.id));
        assert!(book.get(&saved.id).is_none());
    }

    #[test]
    fn stepping_goes_around() {
        let mut book = VoiceBook::default();
        let all = book.all();
        assert_eq!(book.neighbour(1).as_ref(), Some(&all[0].id));
        book.file.current = Some(all[0].id.clone());
        assert_eq!(book.neighbour(-1), all.last().map(|v| v.id.clone()));
        assert_eq!(book.neighbour(1).as_ref(), Some(&all[1].id));
    }
}
