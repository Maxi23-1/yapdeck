//! What pressing a sound does, and what is playing right now.

use crate::{
    app::App,
    error::{AppError, Result},
    gain,
    hotkeys::{Combo, Key},
    model::{PlayMode, Settings, Sound, Target},
    queue::{Queue, Turn},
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
pub struct Active {
    pub id: u64,
    pub sound: Id,
    duration: f32,
    to_mic: bool,
    started: bool,
    /// Fading out.
    pub stopping: bool,
    pub paused: bool,
    looping: bool,
    /// Its turn in the queue, and not pressed by hand.
    pub queued: bool,
}

/// Who starts something, and how.
pub enum Start {
    ByHand,
    /// Something that is made on the way.
    Stream(Box<dyn Stream>),
    /// Rises from silence over this many seconds.
    Queue(f32),
}

/// What a report from the engine changed.
pub struct Followed {
    /// [`Playback::describe`] is different now.
    visible: bool,
    /// What is over, or never began.
    pub gone: Option<Active>,
}

#[derive(Default)]
pub struct Playback {
    pub active: Vec<Active>,
    pub queue: Queue,
    /// What the queue is doing right now.
    pub turn: Turn,
    /// What each random button has played since it last went through everything.
    recent: HashMap<String, Vec<Id>>,
    muted: bool,
}

impl Playback {
    fn is_playing(&self, sound: &str) -> bool {
        let pressed = |a: &Active| a.sound == sound && !a.stopping && !a.queued;
        self.active.iter().any(pressed)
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

    /// Applies a report from the engine.
    fn follow(&mut self, event: &Event) -> Followed {
        let over = match event {
            Event::Started { id, .. } => {
                if let Some(active) = self.active.iter_mut().find(|a| a.id == *id) {
                    active.started = true;
                }
                None
            }
            Event::Ended { id, .. } => self.active.iter().position(|a| a.id == *id),
            // Requests are answered in order, so the oldest one still waiting is meant.
            Event::Failed { sound, .. } => {
                let waiting = |a: &Active| !a.started && a.sound == *sound;
                self.active.iter().position(waiting)
            }
            Event::Cue { .. } => None,
        };
        let gone = over.map(|at| self.active.remove(at));
        Followed {
            visible: gone.as_ref().is_some_and(|active| !active.stopping),
            gone,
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
    /// Seconds into it.
    pub start: f32,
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
        let mut started = None;
        let held;
        {
            let mut playback = lock(&self.playback);
            let solo = sound.solo || settings.solo_by_default;
            for step in steps(mode, solo, playback.is_playing(id)) {
                match step {
                    Step::StopAll => {
                        self.stop_pressed(&mut playback, |_| true, &settings);
                    }
                    Step::StopThis => {
                        self.stop_pressed(&mut playback, |active| active.sound == id, &settings);
                    }
                    Step::Start { looping } => {
                        let play = Play {
                            looping,
                            ..self.play_of(&sound, &settings)
                        };
                        started = Some(self.start(&mut playback, play, Start::ByHand));
                    }
                }
            }
            let alone = started.filter(|_| solo);
            held = alone.is_some_and(|id| self.hold_queue(&mut playback, id));
        }
        self.playing_changed();
        if held {
            self.announce_queue();
        }
        if started.is_some() {
            self.count_play(id);
        }
        Ok(())
    }

    /// How a sound of the library is played, from its beginning to its end.
    pub fn play_of(&self, sound: &Sound, settings: &Settings) -> Play {
        Play {
            sound: sound.id.clone(),
            path: self.sound_file(sound),
            gain: sound_gain(sound, settings),
            start: 0.0,
            looping: false,
            to_monitor: sound.target != Some(Target::Others),
            to_mic: sound.target != Some(Target::Me) && self.reaches_others(),
            duration: Some(sound.duration),
        }
    }

    /// Stops sounds that were pressed by hand. The queue has nothing to do with those.
    pub fn stop_pressed(
        &self,
        playback: &mut Playback,
        which: impl Fn(&Active) -> bool,
        settings: &Settings,
    ) -> bool {
        let mut any = false;
        for active in &mut playback.active {
            if !active.queued && !active.stopping && which(active) {
                active.stopping = true;
                self.engine.stop(active.id, settings.fade());
                any = true;
            }
        }
        any
    }

    /// Stops a sound wherever it was pressed, but not its turn in the queue.
    fn let_go(&self, sound: &str) {
        let settings = self.settings();
        let is_it = |active: &Active| active.sound == sound;
        if self.stop_pressed(&mut lock(&self.playback), is_it, &settings) {
            self.playing_changed();
        }
    }

    /// Lets go of a sound's button.
    pub fn release(&self, id: &str) {
        let mode = lock(&self.library).sound(id).map(|sound| sound.mode);
        let settings = self.settings();
        if mode.map(|mode| mode.unwrap_or(settings.default_mode)) == Some(PlayMode::Hold) {
            self.let_go(id);
        }
    }

    pub fn preview(&self, preview: Preview) {
        self.let_go(&preview.id);
        let play = Play {
            sound: preview.id,
            path: preview.path,
            gain: preview.gain,
            start: preview.start,
            looping: false,
            to_monitor: true,
            to_mic: preview.to_others && self.reaches_others(),
            duration: Some(preview.duration),
        };
        self.start(&mut lock(&self.playback), play, Start::ByHand);
        self.playing_changed();
    }

    /// Plays something that is made on the way, instead of whatever plays under the same name.
    pub fn play_stream(&self, play: Play, stream: Box<dyn Stream>) {
        self.let_go(&play.sound);
        self.start(&mut lock(&self.playback), play, Start::Stream(stream));
        self.playing_changed();
    }

    /// The caller holds the lock, so the engine's answer cannot overtake the entry made here.
    pub fn start(&self, playback: &mut Playback, play: Play, start: Start) -> u64 {
        let mut active = Active {
            id: 0,
            sound: play.sound.clone(),
            duration: play.duration.unwrap_or(0.0),
            to_mic: play.to_mic,
            started: false,
            stopping: false,
            paused: false,
            looping: play.looping,
            queued: matches!(start, Start::Queue(_)),
        };
        if active.to_mic && !playback.muted {
            // Before the sound, so that its beginning is not cut off.
            talk::hold(self.talk_key());
        }
        let id = match start {
            Start::ByHand => self.engine.play(play),
            Start::Stream(stream) => self.engine.play_stream(play, stream),
            Start::Queue(fade) => self.engine.fade_in(play, fade),
        };
        active.id = id;
        playback.active.push(active);
        id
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
        if self.is_queued(id) {
            self.queue_stop();
        } else if lock(&self.playback).mark_stopping(|active| active.id == id) {
            self.engine.stop(id, self.settings().fade());
            self.playing_changed();
        }
    }

    /// Stops a sound everywhere, because its file is about to change or to go away. The queue goes
    /// on with the next one.
    pub fn stop_sound(&self, sound: &str) {
        self.queue_leave(sound);
        if lock(&self.playback).mark_stopping(|active| active.sound == sound) {
            self.engine.stop_sound(sound, self.settings().fade());
            self.playing_changed();
        }
    }

    /// Silence at once. The queue stops too, and keeps its place.
    pub fn stop_all(&self) {
        self.stop_decks();
        self.queue_stop();
        if lock(&self.playback).mark_stopping(|_| true) {
            self.engine.stop_all(self.settings().fade());
            self.playing_changed();
        }
    }

    fn is_queued(&self, id: u64) -> bool {
        let playback = lock(&self.playback);
        let active = playback.active.iter().find(|active| active.id == id);
        active.is_some_and(|active| active.queued)
    }

    pub fn pause(&self, id: u64, paused: bool) {
        if self.is_queued(id) {
            return self.queue_pause(paused);
        }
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
        let mut playback = lock(&self.playback);
        let followed = playback.follow(&event);
        let queue = self.follow_queue(&mut playback, &event, &followed);
        if queue {
            self.queue_changed(playback);
        } else {
            drop(playback);
            self.refresh_talk();
        }
        // The queue has its own way of saying so.
        let pressed = !followed.gone.is_some_and(|gone| gone.queued);
        if let (Event::Failed { sound, reason }, true) = (&event, pressed) {
            let title = lock(&self.library).sound(sound).map(|s| s.title.clone());
            let title = title.unwrap_or_default();
            self.problem("playback", format!("{title}: {reason}"));
        }
        if followed.visible && !queue {
            self.announce_playing();
        }
    }

    pub fn playing_changed(&self) {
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

    pub fn count_play(&self, id: &str) {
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
            queued: false,
        }
    }

    #[test]
    fn follows_the_engine() {
        let mut playback = Playback {
            active: vec![active(1, "a"), active(2, "a")],
            ..Playback::default()
        };
        let sound = "a".to_owned();
        let mut follow = |event: Event| {
            let followed = playback.follow(&event);
            (followed.visible, followed.gone.map(|active| active.id))
        };
        let (id, reason) = (1, String::new());
        let failed = Event::Failed {
            sound: sound.clone(),
            reason,
        };
        let started = Event::Started {
            id,
            sound: sound.clone(),
        };
        assert_eq!(follow(started), (false, None));
        assert_eq!(follow(failed.clone()), (true, Some(2)));
        assert_eq!(follow(failed), (false, None));
        assert_eq!(playback.active.len(), 1);

        playback.mark_stopping(|_| true);
        assert!(!playback.is_playing("a"));
        let gone = playback.follow(&Event::Ended { id, sound });
        assert!(!gone.visible && gone.gone.is_some());
        assert!(playback.active.is_empty());
    }

    #[test]
    fn a_turn_in_the_queue_is_not_a_press() {
        let mut playback = Playback {
            active: vec![active(1, "a")],
            ..Playback::default()
        };
        playback.active[0].queued = true;
        assert!(!playback.is_playing("a"));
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
