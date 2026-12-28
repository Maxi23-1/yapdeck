//! The queue: sounds that play one after another, on top of which any other can be pressed.
//!
//! It lives next to [`Playback`] behind the same lock, because each of the engine's reports may
//! move it on. The engine also says when a sound is about to end, so nothing here watches a clock.

mod list;

pub use list::{Queue, Repeat};

use crate::{
    app::{self, App},
    error::{AppError, Result},
    model::Library,
    playback::{Followed, Playback, Start},
    store::Document,
    util::{lock, random_below, Id},
};
use list::{overlap, too_soon, Entry};
use serde::{Deserialize, Serialize};
use std::{
    sync::MutexGuard,
    time::{Duration, Instant},
};
use yapdeck_engine::{Event, Play};

/// "Previous" starts the sound over after this many seconds, and goes back before.
const RESTART: f32 = 3.0;
/// Sounds at least this long go on where they were stopped. Shorter ones start over.
const LONG: f32 = 30.0;
/// The queue gives up after this many sounds in a row that nobody can hear.
const UNHEARD: u32 = 3;

/// What the queue is doing right now. None of it is saved.
#[derive(Default)]
pub struct Turn {
    /// The playback of the current entry.
    playing: Option<u64>,
    since: Option<Instant>,
    /// How long it should last from then on, in seconds.
    expected: f32,
    /// What the engine was asked to announce, in seconds before the end.
    cue: Option<f32>,
    /// The pause before the current entry. Each one has another number, so that one that was
    /// called off does nothing.
    waiting: bool,
    waits: u64,
    /// The sound that plays alone. The queue goes on once it is over.
    held_by: Option<u64>,
    /// How many sounds in a row ended before anybody could hear them.
    unheard: u32,
    /// The entries before the last ones were thrown away.
    before: Option<Queue>,
    news: News,
}

/// To be told once the lock is free.
#[derive(Default)]
struct News {
    started: Vec<Id>,
    /// Sounds that could not be played.
    skipped: Vec<Id>,
    gave_up: bool,
}

impl Turn {
    fn is_on(&self) -> bool {
        self.playing.is_some() || self.waiting || self.held_by.is_some()
    }

    fn call_off(&mut self) {
        self.waiting = false;
        self.waits += 1;
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Stopped,
    Playing,
    Paused,
    /// Between two sounds.
    Waiting,
}

#[derive(Clone, Debug, Serialize)]
pub struct EntryState {
    id: u64,
    sound: Id,
    failed: bool,
}

/// What the window knows about the queue.
#[derive(Clone, Debug, Serialize)]
pub struct QueueState {
    entries: Vec<EntryState>,
    at: usize,
    status: Status,
    /// Which of the sounds that play is its own.
    playing: Option<u64>,
    shuffle: bool,
    repeat: Repeat,
    between: f32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Options {
    shuffle: Option<bool>,
    repeat: Option<Repeat>,
    between: Option<f32>,
}

fn is_paused(playback: &Playback) -> bool {
    let current = |id| playback.active.iter().find(|active| active.id == id);
    let current = playback.turn.playing.and_then(current);
    current.is_some_and(|active| active.paused)
}

/// Whether an entry is worth trying.
fn can_play<'a>(library: &'a Library, except: Option<&'a str>) -> impl Fn(&Entry) -> bool + 'a {
    move |entry| {
        let sound = entry.sound.as_str();
        !entry.failed && except != Some(sound) && library.sound(sound).is_some()
    }
}

/// Everything gets another chance when the user presses play.
fn forgive(playback: &mut Playback) {
    let entries = &mut playback.queue.entries;
    entries.iter_mut().for_each(|entry| entry.failed = false);
    playback.turn.unheard = 0;
}

impl App {
    pub fn queue_state(&self) -> QueueState {
        let playback = lock(&self.playback);
        let (queue, turn) = (&playback.queue, &playback.turn);
        let entries = queue.entries.iter().map(|entry| EntryState {
            id: entry.id,
            sound: entry.sound.clone(),
            failed: entry.failed,
        });
        QueueState {
            entries: entries.collect(),
            at: queue.at,
            status: match turn.playing {
                Some(_) if is_paused(&playback) => Status::Paused,
                Some(_) => Status::Playing,
                None if turn.waiting || turn.held_by.is_some() => Status::Waiting,
                None => Status::Stopped,
            },
            playing: turn.playing,
            shuffle: queue.shuffle,
            repeat: queue.repeat,
            between: queue.between,
        }
    }

    /// Saves and tells everybody. Call after every change, with the lock it was made under.
    pub fn queue_changed(&self, mut playback: MutexGuard<Playback>) {
        self.aim(&mut playback);
        let news = std::mem::take(&mut playback.turn.news);
        drop(playback);
        self.saver.mark(Document::Queue);
        self.announce_queue();
        self.playing_changed();
        for sound in &news.started {
            self.count_play(sound);
        }
        if let Some(sound) = news.skipped.last() {
            let title = lock(&self.library).sound(sound).map(|s| s.title.clone());
            self.problem("queueSkipped", title.unwrap_or_default());
        }
        if news.gave_up {
            self.problem("queueUnheard", "");
        }
    }

    // What the user can do

    /// Adds sounds in front of what comes, or at the end. Nothing starts to play because of it.
    pub fn queue_add(&self, sounds: Vec<Id>, next: bool) -> Vec<u64> {
        let mut playback = lock(&self.playback);
        let ids = playback.queue.add(sounds, next, random_below);
        self.queue_changed(playback);
        ids
    }

    /// Plays a whole collection, given its name or id, instead of what was in the queue. Shuffle
    /// stays as it is unless something is asked for.
    pub fn play_collection(&self, name: &str, shuffle: Option<bool>) -> Result<()> {
        let sounds: Vec<Id> = {
            let library = lock(&self.library);
            let wanted = name.to_lowercase();
            let all = &library.collections;
            let by_id = all.iter().find(|c| c.id == name);
            let by_name = || all.iter().find(|c| c.name.to_lowercase() == wanted);
            let found = by_id.or_else(by_name).ok_or_else(AppError::not_found)?;
            let inside = library.in_collection(&found.id);
            inside.map(|sound| sound.id.clone()).collect()
        };
        self.queue_replace(sounds, None, shuffle);
        Ok(())
    }

    /// Plays these sounds instead of what was in the queue.
    pub fn queue_replace(&self, sounds: Vec<Id>, first: Option<usize>, shuffle: Option<bool>) {
        let mut playback = lock(&self.playback);
        self.halt(&mut playback);
        self.remember_entries(&mut playback);
        playback.queue.shuffle = shuffle.unwrap_or(playback.queue.shuffle);
        playback.queue.replace(sounds, first, random_below);
        forgive(&mut playback);
        self.begin_turn(&mut playback);
        self.queue_changed(playback);
    }

    /// Goes on, or starts a certain entry.
    pub fn queue_play(&self, entry: Option<u64>) -> Result<()> {
        let mut playback = lock(&self.playback);
        forgive(&mut playback);
        if let Some(entry) = entry {
            if !playback.queue.jump(entry) {
                return Err(AppError::not_found());
            }
            self.halt(&mut playback);
            self.begin_turn(&mut playback);
        } else if playback.turn.playing.is_some() {
            self.set_paused(&mut playback, false);
        } else {
            self.begin_turn(&mut playback);
        }
        self.queue_changed(playback);
        Ok(())
    }

    pub fn queue_pause(&self, paused: bool) {
        if !paused {
            // There is no entry to miss.
            let _ = self.queue_play(None);
            return;
        }
        let mut playback = lock(&self.playback);
        if playback.turn.playing.is_some() {
            self.set_paused(&mut playback, true);
        } else {
            self.halt(&mut playback);
        }
        self.queue_changed(playback);
    }

    /// One key for both.
    pub fn queue_toggle(&self) {
        let goes_on = {
            let playback = lock(&self.playback);
            playback.turn.is_on() && !is_paused(&playback)
        };
        self.queue_pause(goes_on);
    }

    pub fn queue_next(&self) {
        let mut playback = lock(&self.playback);
        forgive(&mut playback);
        let fresh = !playback.turn.is_on() && playback.queue.resume == 0.0;
        if fresh && playback.queue.current().is_some() {
            // What comes next has not begun yet.
            self.begin_turn(&mut playback);
        } else {
            self.halt(&mut playback);
            self.go_on(&mut playback, true, None);
        }
        self.queue_changed(playback);
    }

    pub fn queue_previous(&self) {
        let mut playback = lock(&self.playback);
        let place = playback.turn.playing.map(|id| (id, self.place_of(id)));
        forgive(&mut playback);
        let back = !place.is_some_and(|(_, seconds)| seconds > RESTART) && {
            let library = lock(&self.library);
            playback.queue.go_back(can_play(&library, None))
        };
        match place {
            Some((id, _)) if !back => {
                self.engine.seek(id, 0.0);
                self.set_paused(&mut playback, false);
            }
            _ => {
                self.halt(&mut playback);
                self.begin_turn(&mut playback);
            }
        }
        self.queue_changed(playback);
    }

    /// Stops and keeps the place, which is also where a long sound goes on later.
    pub fn queue_stop(&self) {
        let mut playback = lock(&self.playback);
        if !playback.turn.is_on() {
            return;
        }
        let playing = playback.turn.playing;
        if let Some(id) = playing.filter(|_| playback.turn.expected >= LONG) {
            playback.queue.resume = self.place_of(id);
        }
        self.halt(&mut playback);
        self.queue_changed(playback);
    }

    pub fn queue_remove(&self, entries: &[u64]) {
        let mut playback = lock(&self.playback);
        self.remember_entries(&mut playback);
        let goes_on = playback.turn.is_on() && !is_paused(&playback);
        if playback.queue.remove(entries) {
            self.halt(&mut playback);
            let queue = &playback.queue;
            if goes_on && (queue.current().is_some() || queue.repeat == Repeat::All) {
                self.begin_turn(&mut playback);
            }
        }
        self.queue_changed(playback);
    }

    /// Everything goes, except what plays right now.
    pub fn queue_clear(&self) {
        let mut playback = lock(&self.playback);
        self.remember_entries(&mut playback);
        playback.queue.clear();
        self.queue_changed(playback);
    }

    /// Takes back the last time that entries were thrown away.
    pub fn queue_undo(&self) {
        let mut playback = lock(&self.playback);
        let Some(before) = playback.turn.before.take() else {
            return;
        };
        let playing = playback.queue.current().filter(|_| playback.queue.live);
        let playing = playing.map(|entry| entry.id);
        let there = playing.and_then(|id| before.entries.iter().position(|e| e.id == id));
        if there.is_none() {
            self.halt(&mut playback);
        }
        let queue = &mut playback.queue;
        queue.entries = before.entries;
        queue.at = there.unwrap_or(before.at);
        queue.resume = if there.is_some() { 0.0 } else { before.resume };
        queue.shuffle = before.shuffle;
        self.queue_changed(playback);
    }

    pub fn queue_move(&self, entries: &[u64], before: Option<u64>) {
        let mut playback = lock(&self.playback);
        playback.queue.move_before(entries, before);
        self.queue_changed(playback);
    }

    pub fn queue_options(&self, options: Options) {
        let mut playback = lock(&self.playback);
        let queue = &mut playback.queue;
        if let Some(on) = options.shuffle {
            queue.set_shuffle(on, random_below);
        }
        queue.repeat = options.repeat.unwrap_or(queue.repeat);
        queue.set_between(options.between.unwrap_or(queue.between));
        self.queue_changed(playback);
    }

    // What happens by itself

    /// Moves on when the engine reports that something is over, or about to be. True if the queue
    /// had anything to do with it.
    pub fn follow_queue(
        &self,
        playback: &mut Playback,
        event: &Event,
        followed: &Followed,
    ) -> bool {
        if let Event::Cue { id, left } = event {
            let current = playback.turn.playing == Some(*id);
            if current {
                self.cross(playback, *left);
            }
            return current;
        }
        let Some(gone) = &followed.gone else {
            return false;
        };
        let turn = &mut playback.turn;
        if turn.held_by == Some(gone.id) {
            turn.held_by = None;
            match turn.playing {
                Some(_) => self.set_paused(playback, false),
                None => self.begin_turn(playback),
            }
            return true;
        }
        if turn.playing != Some(gone.id) {
            return false;
        }
        turn.playing = None;
        if matches!(event, Event::Failed { .. }) {
            turn.news.skipped.push(gone.sound.clone());
            if let Some(entry) = playback.queue.current_mut() {
                entry.failed = true;
            }
        } else {
            let lasted = turn
                .since
                .map_or(0.0, |since| since.elapsed().as_secs_f32());
            turn.unheard = match too_soon(lasted, turn.expected) {
                true => turn.unheard + 1,
                false => 0,
            };
            if turn.unheard >= UNHEARD {
                turn.news.gave_up = true;
                turn.unheard = 0;
                self.halt(playback);
                return true;
            }
            if playback.queue.between > 0.0 {
                self.pause_between(playback);
                return true;
            }
        }
        self.go_on(playback, false, None);
        true
    }

    /// Leaves a sound whose file is about to change or to go away.
    pub fn queue_leave(&self, sound: &str) {
        let mut playback = lock(&self.playback);
        let is_it = |entry: &Entry| entry.sound == sound;
        if playback.turn.playing.is_none() || !playback.queue.current().is_some_and(is_it) {
            return;
        }
        let goes_on = !is_paused(&playback) && playback.turn.held_by.is_none();
        self.halt(&mut playback);
        if goes_on {
            self.go_on(&mut playback, false, Some(sound));
        }
        self.queue_changed(playback);
    }

    /// Lets a sound that was pressed by hand play alone. True if there was something to hold.
    pub fn hold_queue(&self, playback: &mut Playback, by: u64) -> bool {
        let turn = &mut playback.turn;
        if !turn.is_on() || (is_paused(playback) && playback.turn.held_by.is_none()) {
            return false;
        }
        if playback.turn.playing.is_some() {
            self.set_paused(playback, true);
        }
        playback.turn.call_off();
        playback.turn.held_by = Some(by);
        true
    }

    /// Starts the entry whose turn it is, or the next one that works.
    fn begin_turn(&self, playback: &mut Playback) {
        let ready = {
            let library = lock(&self.library);
            let queue = &mut playback.queue;
            queue.settle(can_play(&library, None), random_below)
        };
        if ready {
            self.start_entry(playback, 0.0);
        }
    }

    /// Plays what comes next, or ends the queue.
    fn go_on(&self, playback: &mut Playback, by_hand: bool, except: Option<&str>) {
        playback.queue.live = false;
        let more = {
            let library = lock(&self.library);
            let queue = &mut playback.queue;
            queue.advance(by_hand, can_play(&library, except), random_below)
        };
        if more {
            self.start_entry(playback, 0.0);
        }
    }

    /// Lets the current sound fade away under the next one.
    fn cross(&self, playback: &mut Playback, left: f32) {
        (playback.turn.cue, playback.turn.unheard) = (None, 0);
        let library = lock(&self.library);
        let queue = &mut playback.queue;
        // With nothing to cross into, it plays to its end.
        if queue.following(can_play(&library, None)).is_none()
            || !queue.advance(false, can_play(&library, None), random_below)
        {
            return;
        }
        let next = queue
            .current()
            .and_then(|entry| library.sound(&entry.sound));
        let next = next.map_or(0.0, |sound| sound.duration);
        drop(library);
        let old = playback.turn.playing.take();
        for active in playback.active.iter_mut().filter(|a| Some(a.id) == old) {
            active.stopping = true;
            self.engine.fade_out(active.id, left);
        }
        self.start_entry(playback, left.min(next / 2.0));
    }

    /// The silence between two sounds. The next one is chosen already.
    fn pause_between(&self, playback: &mut Playback) {
        let more = {
            let library = lock(&self.library);
            let queue = &mut playback.queue;
            queue.advance(false, can_play(&library, None), random_below)
        };
        playback.queue.live = more;
        if !more {
            return;
        }
        let turn = &mut playback.turn;
        turn.call_off();
        turn.waiting = true;
        let (handle, number) = (self.handle.clone(), turn.waits);
        let pause = Duration::from_secs_f32(playback.queue.between);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(pause).await;
            app::with(&handle, |app| {
                let mut playback = lock(&app.playback);
                if playback.turn.waiting && playback.turn.waits == number {
                    app.begin_turn(&mut playback);
                    app.queue_changed(playback);
                }
            });
        });
    }

    fn start_entry(&self, playback: &mut Playback, fade: f32) {
        let Some(entry) = playback.queue.current() else {
            return;
        };
        let Some(sound) = lock(&self.library).sound(&entry.sound).cloned() else {
            return;
        };
        let settings = self.settings();
        if sound.solo || settings.solo_by_default {
            self.stop_pressed(playback, |_| true, &settings);
        }
        // The middle of a file is no place to begin without a short fade.
        let start = std::mem::take(&mut playback.queue.resume);
        let (start, fade) = if start > 0.0 && start < sound.duration - 1.0 {
            (start, fade.max(0.05))
        } else {
            (0.0, fade)
        };
        let play = Play {
            start,
            ..self.play_of(&sound, &settings)
        };
        let id = self.start(playback, play, Start::Queue(fade));
        playback.queue.live = true;
        let turn = &mut playback.turn;
        turn.call_off();
        turn.held_by = None;
        turn.playing = Some(id);
        turn.cue = None;
        turn.since = Some(Instant::now());
        turn.expected = sound.duration - start;
        turn.news.started.push(sound.id);
    }

    /// Stops what the queue plays. Its place stays the same.
    fn halt(&self, playback: &mut Playback) {
        let fade = self.settings().fade();
        for active in playback.active.iter_mut().filter(|a| a.queued) {
            active.stopping = true;
            self.engine.stop(active.id, fade);
        }
        playback.queue.live = false;
        let turn = &mut playback.turn;
        turn.call_off();
        (turn.playing, turn.held_by, turn.cue) = (None, None, None);
    }

    fn set_paused(&self, playback: &mut Playback, paused: bool) {
        playback.turn.held_by = None;
        // Two of them while they cross.
        for active in playback.active.iter_mut().filter(|a| a.queued) {
            active.paused = paused;
            self.engine.pause(active.id, paused);
        }
    }

    /// Asks the engine to say when it is time for the next sound.
    fn aim(&self, playback: &mut Playback) {
        let Some(id) = playback.turn.playing else {
            return;
        };
        let (queue, wanted) = (&playback.queue, -playback.queue.between);
        let cue = if wanted > 0.0 {
            let library = lock(&self.library);
            let length = |entry: &Entry| library.sound(&entry.sound).map(|s| s.duration);
            let current = queue.current().and_then(length);
            let next = queue.following(can_play(&library, None)).and_then(length);
            let seconds = current.zip(next).map(|(a, b)| overlap(wanted, a, b));
            seconds.filter(|seconds| *seconds > 0.0)
        } else {
            None
        };
        if playback.turn.cue != cue {
            playback.turn.cue = cue;
            self.engine.cue(id, cue);
        }
    }

    fn place_of(&self, playing: u64) -> f32 {
        let playing_now = self.engine.now_playing();
        let place = playing_now.iter().find(|now| now.id == playing);
        place.map_or(0.0, |now| now.position)
    }

    fn remember_entries(&self, playback: &mut Playback) {
        if !playback.queue.entries.is_empty() {
            playback.turn.before = Some(playback.queue.clone());
        }
    }
}
