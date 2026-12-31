//! What the user asks for, and what that means once every open question has an answer.

use serde::{Deserialize, Serialize};

/// Songs that one mashup can be made of.
pub const MOST_SONGS: usize = 4;

/// What kind of mashup it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// Whatever suits these songs best.
    #[default]
    Auto,
    /// One voice over the music of the others.
    Vocal,
    /// The voices trade, in ever shorter turns.
    Duel,
    /// Straight to the drops, and hardly a moment to breathe.
    Party,
    /// Long build-ups and huge drops.
    Festival,
    /// Slow and soft, without a single drop.
    Chill,
    /// The best of every song, one into the next.
    Medley,
    /// Under a minute, beginning with the best moment.
    Short,
}

impl Preset {
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::Vocal,
        Self::Duel,
        Self::Party,
        Self::Festival,
        Self::Chill,
        Self::Medley,
        Self::Short,
    ];
}

/// Who gets to sing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Voices {
    One,
    /// One after the other.
    Turns,
    /// One leads, and the others answer in its pauses.
    Together,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Slow,
    Middle,
    Fast,
}

/// How closely the songs are woven into each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weave {
    /// Something changes hands every few bars, and every song is there all the time.
    Always,
    /// The same, in longer turns.
    Often,
    /// Every section has its own singer and its own band.
    Parts,
}

/// How a drop is announced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DropKind {
    /// Noise that rises, and then a breath of silence.
    Riser,
    /// The snare of the song, faster and faster.
    Snare,
    /// The music gets stuck, in ever shorter pieces.
    Stutter,
    /// A word of the singer, chopped shorter and shorter.
    Vocal,
    /// Everything slows down like a tape that is stopped.
    Tape,
    /// It drops, takes it back, and drops again with the other song.
    Double,
    /// The song builds up to its own drop, and nobody helps it.
    Own,
    /// The music is gone for a bar, and only the voice is left.
    Hold,
    /// Everything sinks under water until it hits.
    Filter,
    /// The music gets lost in its own echo.
    Echo,
    /// The record is pulled back.
    Spin,
    /// A fast rhythm is cut into the music.
    Gate,
    /// The music goes far away, and a heart beats faster and faster.
    Heart,
    /// A siren wails above everything.
    Siren,
}

impl DropKind {
    pub const ALL: [Self; 14] = [
        Self::Riser,
        Self::Snare,
        Self::Stutter,
        Self::Vocal,
        Self::Tape,
        Self::Double,
        Self::Own,
        Self::Hold,
        Self::Filter,
        Self::Echo,
        Self::Spin,
        Self::Gate,
        Self::Heart,
        Self::Siren,
    ];
}

/// Everything but the seed and the preset can be left open. Songs are places in the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wish {
    /// Another number gives another version.
    pub seed: u64,
    pub preset: Preset,
    /// 0 is safe, 1 is wild.
    pub chaos: Option<f32>,
    pub voices: Option<Voices>,
    pub weave: Option<Weave>,
    /// Who sings first, or all the time if there is only one voice.
    pub lead: Option<usize>,
    /// Whose drums are used.
    pub beat: Option<usize>,
    /// Songs that are never heard singing.
    pub muted: Vec<usize>,
    /// About how long it should be.
    pub seconds: Option<f32>,
    /// 0 is calm, 1 is as much as there is.
    pub energy: Option<f32>,
    pub tempo: Option<Speed>,
    pub drops: Option<u8>,
    pub drop_kind: Option<DropKind>,
    /// How much happens between the parts, 0 to 1.
    pub effects: Option<f32>,
    /// Seeds of earlier versions, whose best moments are not used again.
    #[serde(skip)]
    pub avoid: Vec<u64>,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            seed: 1,
            preset: Preset::Auto,
            chaos: None,
            voices: None,
            weave: None,
            lead: None,
            beat: None,
            muted: Vec::new(),
            seconds: None,
            energy: None,
            tempo: None,
            drops: None,
            drop_kind: None,
            effects: None,
            avoid: Vec::new(),
        }
    }
}

/// A wish without open questions, within what is possible.
#[derive(Clone, Debug, PartialEq)]
pub struct Taste {
    pub seed: u64,
    pub preset: Preset,
    pub chaos: f32,
    /// Nothing if it is up to the songs.
    pub voices: Option<Voices>,
    pub weave: Weave,
    pub lead: Option<usize>,
    pub beat: Option<usize>,
    pub muted: [bool; MOST_SONGS],
    pub seconds: f64,
    pub energy: f32,
    pub tempo: Option<Speed>,
    pub drops: Option<usize>,
    pub drop_kind: Option<DropKind>,
    pub effects: f32,
}

impl Taste {
    pub fn is_woven(&self) -> bool {
        self.weave != Weave::Parts
    }
}

/// A number from outside, which may be anything.
fn within(value: Option<f32>, usual: f32, least: f32, most: f32) -> f32 {
    let value = value.filter(|x| x.is_finite()).unwrap_or(usual);
    value.clamp(least, most)
}

impl Wish {
    /// About how many seconds a mashup of so many songs will last.
    pub fn length(&self, songs: usize) -> f64 {
        let more = songs.clamp(2, MOST_SONGS) as f32 - 2.0;
        let usual = match self.preset {
            Preset::Auto => 190.0 + 20.0 * more,
            Preset::Vocal => 180.0 + 10.0 * more,
            Preset::Duel => 160.0 + 20.0 * more,
            Preset::Party => 165.0 + 20.0 * more,
            Preset::Festival => 200.0 + 15.0 * more,
            Preset::Chill => 185.0 + 15.0 * more,
            Preset::Medley => 135.0 + 55.0 * more,
            Preset::Short => 48.0,
        };
        let most = if self.preset == Preset::Short {
            58.0
        } else {
            600.0
        };
        f64::from(within(self.seconds, usual, 30.0, most))
    }

    pub(crate) fn taste(&self, songs: usize) -> Taste {
        let (chaos, energy, effects) = match self.preset {
            Preset::Auto => (0.5, 0.65, 0.6),
            Preset::Vocal => (0.25, 0.5, 0.35),
            Preset::Duel => (0.5, 0.7, 0.55),
            Preset::Party => (0.6, 0.95, 0.8),
            Preset::Festival => (0.5, 1.0, 1.0),
            Preset::Chill => (0.3, 0.2, 0.2),
            Preset::Medley => (0.4, 0.7, 0.6),
            Preset::Short => (0.4, 0.85, 0.7),
        };
        let voices = self.voices.or(match self.preset {
            Preset::Vocal => Some(Voices::One),
            Preset::Duel | Preset::Medley => Some(Voices::Turns),
            _ => None,
        });
        let weave = match self.preset {
            // One song after the other is what it is about.
            Preset::Medley => Weave::Parts,
            Preset::Chill => self.weave.unwrap_or(Weave::Often),
            _ => self.weave.unwrap_or(Weave::Always),
        };
        let place = |song: Option<usize>| song.filter(|song| *song < songs.min(MOST_SONGS));
        let mut muted = [false; MOST_SONGS];
        for song in self.muted.iter().filter(|song| **song < MOST_SONGS) {
            muted[*song] = true;
        }
        Taste {
            seed: self.seed,
            preset: self.preset,
            chaos: within(self.chaos, chaos, 0.0, 1.0),
            voices,
            weave,
            lead: place(self.lead),
            beat: place(self.beat),
            muted,
            seconds: self.length(songs),
            energy: within(self.energy, energy, 0.0, 1.0),
            tempo: self.tempo,
            drops: self.drops.map(|drops| usize::from(drops.min(3))),
            drop_kind: self.drop_kind,
            effects: within(self.effects, effects, 0.0, 1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wishes_from_outside_are_bent_into_shape() {
        let wish: Wish = serde_json::from_str(
            r#"{"seed":3,"preset":"duel","chaos":7,"voices":"together","lead":9,"beat":1,
                "muted":[1,40],"seconds":5,"energy":null,"tempo":"fast","drops":200,
                "dropKind":"double"}"#,
        )
        .unwrap();
        let taste = wish.taste(2);
        assert_eq!((taste.chaos, taste.lead, taste.beat), (1.0, None, Some(1)));
        assert_eq!((taste.drops, taste.seconds), (Some(3), 30.0));
        assert_eq!(taste.muted, [false, true, false, false]);
        assert_eq!(taste.drop_kind, Some(DropKind::Double));

        let least: Wish = serde_json::from_str(r#"{"seed":1,"preset":"short"}"#).unwrap();
        assert!(least.length(4) < 60.0);
        let text = serde_json::to_string(&Wish::default()).unwrap();
        assert!(text.contains(r#""dropKind":null"#) && !text.contains("avoid"));
        let mad = Wish {
            energy: Some(f32::NAN),
            ..Wish::default()
        };
        assert!(mad.taste(2).energy.is_finite());
    }
}
