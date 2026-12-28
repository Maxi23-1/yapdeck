use crate::{
    model::{Library, PlayMode, Theme, Voice},
    util::Id,
    voices::VoiceState,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use yapdeck_dsp::Look;
use yapdeck_engine::NowPlaying;

#[derive(Clone, Debug, Serialize)]
pub struct RemoteSound {
    id: Id,
    title: String,
    duration: f32,
    color: Option<u8>,
    emoji: Option<String>,
    collections: Vec<Id>,
    favorite: bool,
    mode: PlayMode,
}

#[derive(Clone, Debug, Serialize)]
pub struct RemoteCollection {
    id: Id,
    name: String,
    color: u8,
    emoji: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RemoteVoice {
    id: Id,
    name: String,
    category: String,
    color: String,
    look: Look,
    favorite: bool,
}

impl From<Voice> for RemoteVoice {
    fn from(voice: Voice) -> Self {
        Self {
            id: voice.id,
            name: voice.name,
            category: voice.category,
            color: voice.color,
            look: voice.look,
            favorite: voice.favorite,
        }
    }
}

pub fn describe_library(
    library: &Library,
    default_mode: PlayMode,
) -> (Vec<RemoteSound>, Vec<RemoteCollection>) {
    let color_of = |id: &Id| library.collections.iter().find(|c| c.id == *id);
    let sounds = library.sounds.iter().map(|sound| RemoteSound {
        id: sound.id.clone(),
        title: sound.title.clone(),
        duration: sound.duration,
        color: sound.color.or_else(|| {
            sound
                .collections
                .first()
                .and_then(color_of)
                .map(|c| c.color)
        }),
        emoji: sound.emoji.clone(),
        collections: sound.collections.clone(),
        favorite: sound.favorite,
        mode: sound.mode.unwrap_or(default_mode),
    });
    let collections = library.collections.iter().map(|c| RemoteCollection {
        id: c.id.clone(),
        name: c.name.clone(),
        color: c.color,
        emoji: c.emoji.clone(),
    });
    (sounds.collect(), collections.collect())
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Volume {
    pub monitor: f32,
    pub mic: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct State {
    pub version: &'static str,
    pub sounds: Vec<RemoteSound>,
    pub collections: Vec<RemoteCollection>,
    pub voices: Vec<RemoteVoice>,
    pub voice: VoiceState,
    pub volume: Volume,
    pub playing: Vec<NowPlaying>,
    pub theme: Theme,
    pub accent: u8,
}

/// Parts of the state that are sent on their own when they change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Topic {
    Library,
    Voices,
    Voice,
    Volume,
    Playing,
    Look,
    Everything,
}

impl Topic {
    pub const ALL: [Self; 7] = [
        Self::Everything,
        Self::Library,
        Self::Voices,
        Self::Voice,
        Self::Volume,
        Self::Playing,
        Self::Look,
    ];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// A message to a phone, as JSON.
#[derive(Clone, Debug)]
pub struct Message(pub Value);

impl Message {
    pub fn new(topic: Topic, state: &State) -> Self {
        Self(match topic {
            Topic::Everything => {
                let mut all = json!(state);
                all["type"] = "state".into();
                all
            }
            Topic::Library => json!({
                "type": "library",
                "sounds": state.sounds,
                "collections": state.collections,
            }),
            Topic::Voices => json!({ "type": "voices", "voices": state.voices }),
            Topic::Voice => json!({ "type": "voice", "voice": state.voice }),
            Topic::Volume => json!({ "type": "volume", "volume": state.volume }),
            Topic::Playing => json!({ "type": "playing", "playing": state.playing }),
            Topic::Look => {
                json!({ "type": "look", "theme": state.theme, "accent": state.accent })
            }
        })
    }

    pub fn problem(kind: &str, detail: &str) -> Self {
        Self(json!({ "type": "error", "error": { "kind": kind, "detail": detail } }))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Command {
    Play {
        sound: Id,
    },
    Release {
        sound: Id,
    },
    Stop {
        sound: Option<Id>,
        id: Option<u64>,
    },
    Random {
        collection: Option<Id>,
    },
    Voice {
        voice: Option<Id>,
    },
    VoiceOn {
        on: Option<bool>,
    },
    HearSelf {
        on: Option<bool>,
    },
    Volume {
        monitor: Option<f32>,
        mic: Option<f32>,
    },
    /// Adds a sound to the queue.
    Queue {
        sound: Id,
        #[serde(default)]
        next: bool,
    },
    /// Plays all of it instead of the queue.
    Collection {
        /// Its name or id.
        collection: String,
        shuffle: Option<bool>,
    },
    Next,
    Previous,
    Pause {
        paused: Option<bool>,
    },
}

impl Command {
    pub const NAMES: [&str; 13] = [
        "play",
        "release",
        "stop",
        "random",
        "voice",
        "voice-on",
        "hear-self",
        "volume",
        "queue",
        "collection",
        "next",
        "previous",
        "pause",
    ];

    /// `POST /api/<name>` with a body is the same as a message of that type.
    pub fn from_request(name: &str, body: &[u8]) -> serde_json::Result<Self> {
        let mut fields: serde_json::Map<String, Value> = if body.trim_ascii().is_empty() {
            Default::default()
        } else {
            serde_json::from_slice(body)?
        };
        fields.insert("type".into(), name.into());
        serde_json::from_value(fields.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_messages_are_the_same() {
        let read = |name, body: &str| Command::from_request(name, body.as_bytes()).unwrap();
        let play = Command::Play { sound: "a".into() };
        assert_eq!(read("play", r#"{"sound":"a","x":1}"#), play);
        let message = r#"{"type":"play","sound":"a"}"#;
        assert_eq!(serde_json::from_str::<Command>(message).unwrap(), play);
        assert_eq!(read("voice-on", ""), Command::VoiceOn { on: None });
        let stop = Command::Stop {
            sound: None,
            id: Some(4),
        };
        assert_eq!(read("stop", r#"{"id":4}"#), stop);
        assert_eq!(read("next", ""), Command::Next);
        assert_eq!(read("pause", ""), Command::Pause { paused: None });
        let queue = Command::Queue {
            sound: "a".into(),
            next: false,
        };
        assert_eq!(read("queue", r#"{"sound":"a"}"#), queue);
        assert!(Command::from_request("play", b"{}").is_err());
        assert!(Command::from_request("format-disk", b"{}").is_err());
        assert!(Command::from_request("play", b"[]").is_err());
    }

    #[test]
    fn sounds_take_the_colour_of_their_collection() {
        let library: Library = serde_json::from_str(
            r#"{ "collections": [{ "id": "c", "name": "C", "color": 7 }],
                 "sounds": [{ "id": "a", "collections": ["c"] },
                            { "id": "b", "color": 2, "collections": ["c"], "mode": "hold" },
                            { "id": "d" }] }"#,
        )
        .unwrap();
        let (sounds, _) = describe_library(&library, PlayMode::Toggle);
        let colors: Vec<_> = sounds.iter().map(|sound| sound.color).collect();
        assert_eq!(colors, [Some(7), Some(2), None]);
        assert_eq!(sounds[0].mode, PlayMode::Toggle);
        assert_eq!(sounds[1].mode, PlayMode::Hold);
    }
}
