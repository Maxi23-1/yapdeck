//! What pressing a sound does, and what is playing right now.

use crate::{
    app::App,
    error::{AppError, Result},
    gain,
    hotkeys::{Combo, Key},
    model::{PlayMode, Settings, Sound, Target},
    talk,
    util::{lock, now_ms, random_below, Id},
};
use std::{collections::HashMap, path::PathBuf};
use yapdeck_engine::{Event, NowPlaying, Play, Stream};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    /// A release will follow.
    Button,
    /// No release will follow, so a sound in `hold` mode plays to its end.
    Once,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    StopAll,
    StopThis,
    Start { looping: bool },
}

/// `playing` tells whether this same sound is already audible.
fn steps(mode: PlayMode, solo: bool, playing: bool) -> Vec<Step> {
    let toggles = matches!(mode, PlayMode::Toggle | PlayMode::Loop);
    if playing && toggles {
        return vec![Step::StopThis];
    }
    let mut steps = Vec::new();
    if solo {
        steps.push(Step::StopAll);
    } else if playing && mode != PlayMode::Overlap {
        steps.push(Step::StopThis);
    }
    steps.push(Step::Start {
        looping: mode == PlayMode::Loop,
    });
    steps
}

#[derive(Clone, Debug)]
struct Active {
    id: u64,
    sound: Id,
    duration: f32,
    to_mic: bool,
    started: bool,
    /// Fading out.
    stopping: bool,
    paused: bool,
    looping: bool,
}

#[derive(Default)]
pub struct Playback {
    active: Vec<Active>,
    /// What each random button has played since it last went through everything.
    recent: HashMap<String, Vec<Id>>,
    muted: bool,
}

impl Playback {
    fn is_playing(&self, sound: &str) -> bool {
        self.active.iter().any(|a| a.sound == sound && !a.stopping)
    }

    /// False if there was nothing to stop.
    fn mark_stopping(&mut self, which: impl Fn(&Active) -> bool) -> bool {
        let mut any = false;
        for active in self.active.iter_mut().filter(|a| !a.stopping && which(a)) {
            active.stopping = true;
            any = true;
        }
        any
    }

    /// Applies a report from the engine. True if [`Self::describe`] changes because of it.
    fn follow(&mut self, event: &Event) -> bool {
        match event {
            Event::Started { id, .. } => {
                if let Some(active) = self.active.iter_mut().find(|a| a.id == *id) {
                    active.started = true;
                }
                false
            }
            Event::Ended { id, .. } => match self.active.iter().position(|a| a.id == *id) {
                Some(at) => !self.active.remove(at).stopping,
                None => false,
            },
            // Requests are answered in order, so the oldest one still waiting is meant.
            Event::Failed { sound, .. } => {
                let waiting = |a: &Active| !a.started && a.sound == *sound;
                match self.active.iter().position(waiting) {
                    Some(at) => !self.active.remove(at).stopping,
                    None => false,
                }
            }
        }
    }

    /// The engine reports positions a moment late, so sounds it has not listed yet are added and
    /// sounds it has not dropped yet are left out.
    fn describe(&self, engine: Vec<NowPlaying>) -> Vec<NowPlaying> {
        self.active
            .iter()
            .filter(|active| !active.stopping)
            .map(
                |active| match engine.iter().find(|now| now.id == active.id) {
                    Some(now) => NowPlaying {
                        paused: active.paused,
                        looping: active.looping,
                        ..now.clone()
                    },
                    None => NowPlaying {
                        id: active.id,
                        sound: active.sound.clone(),
                        position: 0.0,
                        duration: active.duration,
                        paused: active.paused,
                        looping: active.looping,
                    },
                },
            )
            .collect()
    }

    /// Goes through all of `choices` before repeating one, and never plays one twice in a row.
    fn pick(&mut self, button: &str, choices: &[Id]) -> Option<Id> {
        if choices.len() < 2 {
            return choices.first().cloned();
        }
        let recent = self.recent.entry(button.to_owned()).or_default();
        recent.retain(|id| choices.contains(id));
        if recent.len() >= choices.len() {
            recent.drain(..recent.len() - 1);
        }
        let fresh: Vec<&Id> = choices.iter().filter(|id| !recent.contains(id)).collect();
        let picked = (*fresh.get(random_below(fresh.len()))?).clone();
        recent.push(picked.clone());
        Some(picked)
    }
}

/// A file to play that may not be in the library.
pub struct Preview {
    pub id: Id,
    pub path: PathBuf,
    pub duration: f32,
    pub gain: f32,
    pub to_others: bool,
}

pub fn sound_gain(sound: &Sound, settings: &Settings) -> f32 {
    gain::for_sound(
        sound.volume.clamp(0.0, 2.0),
        sound.loudness,
        sound.peak,
        settings.loudness_target(),
    )
}

impl App {
    pub fn press(&self, id: &str, press: Press) -> Result<()> {
        let sound = lock(&self.library).sound(id).cloned();
        let sound = sound.ok_or_else(AppError::not_found)?;
        let settings = self.settings();
        let mode = match (sound.mode.unwrap_or(settings.default_mode), press) {
            (PlayMode::Hold, Press::Once) => PlayMode::Restart,
            (mode, _) => mode,
        };
        let mut started = false;
        {
            let mut playback = lock(&self.playback);
            let solo = sound.solo || settings.solo_by_default;
            for step in steps(mode, solo, playback.is_playing(id)) {
                match step {
                    Step::StopAll => {
                        playback.mark_stopping(|_| true);
                        self.engine.stop_all(settings.fade());
                    }
                    Step::StopThis => {
                        playback.mark_stopping(|active| active.sound == id);
                        self.engine.stop_sound(id, settings.fade());
                    }
                    Step::Start { looping } => {
                        started = true;
                        let play = Play {
                            sound: sound.id.clone(),
                            path: self.sound_file(&sound),
                            gain: sound_gain(&sound, &settings),
                            start: 0.0,
                            looping,
                            to_monitor: sound.target != Some(Target::Others),
                            to_mic: sound.target != Some(Target::Me) && self.reaches_others(),
                            duration: Some(sound.duration),
                        };
                        self.start(&mut playback, play, None);
                    }
                }
            }
        }
        self.playing_changed();
        if started {
            self.count_play(id);
        }
        Ok(())
    }

    /// Lets go of a sound's button.
    pub fn release(&self, id: &str) {
        let mode = lock(&self.library).sound(id).map(|sound| sound.mode);
        let settings = self.settings();
        if mode.map(|mode| mode.unwrap_or(settings.default_mode)) == Some(PlayMode::Hold) {
            self.stop_sound(id);
        }
    }

    pub fn preview(&self, preview: Preview) {
        self.stop_sound(&preview.id);
        let play = Play {
            sound: preview.id,
            path: preview.path,
            gain: preview.gain,
            start: 0.0,
            looping: false,
            to_monitor: true,
            to_mic: preview.to_others && self.reaches_others(),
            duration: Some(preview.duration),
        };
        self.start(&mut lock(&self.playback), play, None);
        self.playing_changed();
    }

    /// Plays something that is made on the way, instead of whatever plays under the same name.
    pub fn play_stream(&self, play: Play, stream: Box<dyn Stream>) {
        self.stop_sound(&play.sound);
        self.start(&mut lock(&self.playback), play, Some(stream));
        self.playing_changed();
    }

    /// The caller holds the lock, so the engine's answer cannot overtake the entry made here.
    fn start(&self, playback: &mut Playback, play: Play, stream: Option<Box<dyn Stream>>) {
        let mut active = Active {
            id: 0,
            sound: play.sound.clone(),
            duration: play.duration.unwrap_or(0.0),
            to_mic: play.to_mic,
            started: false,
            stopping: false,
            paused: false,
            looping: play.looping,
        };
        if active.to_mic && !playback.muted {
            // Before the sound, so that its beginning is not cut off.
            talk::hold(self.talk_key());
        }
        active.id = match stream {
            Some(stream) => self.engine.play_stream(play, stream),
            None => self.engine.play(play),
        };
        playback.active.push(active);
    }

    pub fn play_random(&self, collection: Option<&str>) -> Result<()> {
        let choices: Vec<Id> = lock(&self.library)
            .sounds
            .iter()
            .filter(|sound| collection.is_none_or(|id| sound.collections.iter().any(|c| c == id)))
            .map(|sound| sound.id.clone())
            .collect();
        let button = collection.unwrap_or_default();
        let id = self.pick_random(button, &choices);
        self.press(&id.ok_or_else(AppError::not_found)?, Press::Once)
    }

    pub fn pick_random(&self, button: &str, choices: &[Id]) -> Option<Id> {
        lock(&self.playback).pick(button, choices)
    }

    pub fn stop(&self, id: u64) {
        if lock(&self.playback).mark_stopping(|active| active.id == id) {
            self.engine.stop(id, self.settings().fade());
            self.playing_changed();
        }
    }

    pub fn stop_sound(&self, sound: &str) {
        if lock(&self.playback).mark_stopping(|active| active.sound == sound) {
            self.engine.stop_sound(sound, self.settings().fade());
            self.playing_changed();
        }
    }

    pub fn stop_all(&self) {
        self.stop_decks();
        if lock(&self.playback).mark_stopping(|_| true) {
            self.engine.stop_all(self.settings().fade());
            self.playing_changed();
        }
    }

    pub fn pause(&self, id: u64, paused: bool) {
        for active in lock(&self.playback)
            .active
            .iter_mut()
            .filter(|a| a.id == id)
        {
            active.paused = paused;
        }
        self.engine.pause(id, paused);
        self.playing_changed();
    }

    pub fn set_loop(&self, id: u64, looping: bool) {
        for active in lock(&self.playback)
            .active
            .iter_mut()
            .filter(|a| a.id == id)
        {
            active.looping = looping;
        }
        self.engine.set_loop(id, looping);
        self.playing_changed();
    }

    pub fn now_playing(&self) -> Vec<NowPlaying> {
        lock(&self.playback).describe(self.engine.now_playing())
    }

    /// Runs on the engine's thread.
    pub fn follow_engine(&self, event: Event) {
        let visible = lock(&self.playback).follow(&event);
        if let Event::Failed { sound, reason } = &event {
            let title = lock(&self.library).sound(sound).map(|s| s.title.clone());
            let title = title.unwrap_or_default();
            self.problem("playback", format!("{title}: {reason}"));
        }
        self.refresh_talk();
        if visible {
            self.announce_playing();
        }
    }

    fn playing_changed(&self) {
        self.refresh_talk();
        self.announce_playing();
    }

    /// Presses or releases the push-to-talk key as needed.
    pub fn refresh_talk(&self) {
        let playback = lock(&self.playback);
        let heard = |active: &Active| active.to_mic && !active.paused;
        let needed = !playback.muted && playback.active.iter().any(heard);
        talk::hold(needed.then(|| self.talk_key()).flatten());
    }

    /// The key to hold while others hear a sound, if the user wants that.
    fn talk_key(&self) -> Option<Key> {
        let settings = self.settings();
        let name = self
            .profile_talk_key()
            .or(settings.talk_key.filter(|_| settings.auto_talk))?;
        Combo::parse(&name).map(|combo| combo.key)
    }

    pub fn toggle_mute(&self) {
        {
            let mut playback = lock(&self.playback);
            playback.muted = !playback.muted;
        }
        self.apply_audio_settings();
        self.refresh_talk();
        self.announce_mixer();
    }

    pub fn is_muted(&self) -> bool {
        lock(&self.playback).muted
    }

    fn count_play(&self, id: &str) {
        self.change_sound(id, |sound| {
            sound.plays = sound.plays.saturating_add(1);
            sound.last_played = Some(now_ms());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Step = Step::Start { looping: false };

    #[test]
    fn first_press_always_starts() {
        for mode in [
            PlayMode::Restart,
            PlayMode::Toggle,
            PlayMode::Overlap,
            PlayMode::Hold,
        ] {
            assert_eq!(steps(mode, false, false), [START]);
        }
        let looping = [Step::Start { looping: true }];
        assert_eq!(steps(PlayMode::Loop, false, false), looping);
    }

    #[test]
    fn second_press_depends_on_the_mode() {
        let again = |mode| steps(mode, false, true);
        assert_eq!(again(PlayMode::Restart), [Step::StopThis, START]);
        assert_eq!(again(PlayMode::Hold), [Step::StopThis, START]);
        assert_eq!(again(PlayMode::Overlap), [START]);
        assert_eq!(again(PlayMode::Toggle), [Step::StopThis]);
        assert_eq!(again(PlayMode::Loop), [Step::StopThis]);
    }

    #[test]
    fn solo_silences_the_rest_only_when_starting() {
        assert_eq!(steps(PlayMode::Overlap, true, true), [Step::StopAll, START]);
        assert_eq!(steps(PlayMode::Toggle, true, true), [Step::StopThis]);
    }

    fn active(id: u64, sound: &str) -> Active {
        Active {
            id,
            sound: sound.into(),
            duration: 3.0,
            to_mic: true,
            started: false,
            stopping: false,
            paused: false,
            looping: false,
        }
    }

    #[test]
    fn follows_the_engine() {
        let mut playback = Playback {
            active: vec![active(1, "a"), active(2, "a")],
            ..Playback::default()
        };
        let sound = || "a".to_owned();
        assert!(!playback.follow(&Event::Started {
            id: 1,
            sound: sound()
        }));
        let failed = Event::Failed {
            sound: sound(),
            reason: String::new(),
        };
        assert!(playback.follow(&failed));
        assert_eq!(playback.active.len(), 1);
        assert_eq!(playback.active[0].id, 1);
        assert!(!playback.follow(&failed));

        playback.mark_stopping(|_| true);
        assert!(!playback.is_playing("a"));
        assert!(!playback.follow(&Event::Ended {
            id: 1,
            sound: sound()
        }));
        assert!(playback.active.is_empty());
    }

    #[test]
    fn lists_new_sounds_at_once_and_drops_stopped_ones() {
        let mut playback = Playback {
            active: vec![active(1, "a"), active(2, "b")],
            ..Playback::default()
        };
        playback.active[0].stopping = true;
        let engine = vec![NowPlaying {
            id: 1,
            sound: "a".into(),
            position: 1.0,
            duration: 3.0,
            paused: false,
            looping: false,
        }];
        let listed = playback.describe(engine);
        assert_eq!(listed.len(), 1);
        assert_eq!((listed[0].id, listed[0].duration), (2, 3.0));
    }

    #[test]
    fn random_goes_through_everything_without_repeats() {
        let choices: Vec<Id> = ["a", "b", "c", "d"].map(Id::from).into();
        let mut playback = Playback::default();
        let mut last = None;
        for _ in 0..20 {
            let mut round: Vec<Id> = Vec::new();
            for _ in 0..3 {
                let picked = playback.pick("x", &choices);
                assert_ne!(picked, last);
                last = picked.clone();
                round.extend(picked);
            }
            round.sort();
            round.dedup();
            assert!(round.len() >= 2);
        }
        assert_eq!(playback.pick("y", &choices[..1]).as_deref(), Some("a"));
        assert_eq!(playback.pick("y", &[]), None);
    }
}
