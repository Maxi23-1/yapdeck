//! What is in the queue and in which order it plays. Nothing in here makes a sound.

use crate::util::Id;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Sounds overlap or wait for each other at most this long, in seconds.
const WIDEST: f32 = 12.0;
/// What has played is forgotten, oldest first, once the queue is longer than this.
const MOST: usize = 5000;

/// A number from 0 up to, but not including, the one given.
type Random = fn(usize) -> usize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// One turn of a sound, which may have several.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub sound: Id,
    /// Its place before shuffling. Means nothing while shuffle is off.
    #[serde(default)]
    order: usize,
    /// It could not be played, and is passed over from now on.
    #[serde(skip)]
    pub failed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Queue {
    pub entries: Vec<Entry>,
    /// The entry whose turn it is. One past the last after everything has played.
    pub at: usize,
    /// It has begun, so what comes next is after it. Otherwise it comes next itself.
    #[serde(skip)]
    pub live: bool,
    /// Where to go on in it, in seconds.
    pub resume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Seconds from one sound to the next. Below zero they overlap.
    pub between: f32,
    next_id: u64,
}

fn shuffle<T>(items: &mut [T], random: Random) {
    for at in (1..items.len()).rev() {
        items.swap(at, random(at + 1));
    }
}

/// How long two sounds overlap. Never more than half of either, so that a short one is still heard.
pub fn overlap(wanted: f32, current: f32, next: f32) -> f32 {
    let seconds = wanted.min(current / 2.0).min(next / 2.0);
    if seconds < 0.05 {
        0.0
    } else {
        seconds
    }
}

/// Whether a sound that ended by itself after `lasted` seconds cannot really have been heard.
pub fn too_soon(lasted: f32, expected: f32) -> bool {
    lasted < expected / 2.0
}

impl Queue {
    /// Makes sense of a file that may be old, or about sounds that are gone.
    pub fn ready(mut self, known: &HashSet<&str>) -> Self {
        let gone = |entry: &Entry| !known.contains(entry.sound.as_str());
        let gone: Vec<u64> = self
            .entries
            .iter()
            .filter(|e| gone(e))
            .map(|e| e.id)
            .collect();
        if self.remove(&gone) || !self.resume.is_finite() {
            self.resume = 0.0;
        }
        self.at = self.at.min(self.entries.len());
        self.set_between(self.between);
        let highest = self.entries.iter().map(|entry| entry.id).max();
        self.next_id = self.next_id.max(highest.unwrap_or(0));
        self
    }

    pub fn set_between(&mut self, seconds: f32) {
        self.between = if seconds.is_finite() {
            seconds.clamp(-WIDEST, WIDEST)
        } else {
            0.0
        };
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.at)
    }

    pub fn current_mut(&mut self) -> Option<&mut Entry> {
        self.entries.get_mut(self.at)
    }

    /// Where what comes next begins.
    fn upcoming(&self) -> usize {
        (self.at + usize::from(self.live)).min(self.entries.len())
    }

    fn entry(&mut self, sound: Id, order: usize) -> Entry {
        self.next_id += 1;
        Entry {
            id: self.next_id,
            sound,
            order,
            failed: false,
        }
    }

    /// Adds sounds at the end, or in front of everything that comes. Returns their entries.
    pub fn add(&mut self, sounds: Vec<Id>, next: bool, random: Random) -> Vec<u64> {
        let last = self.entries.iter().map(|entry| entry.order + 1).max();
        let mut fresh: Vec<Entry> = Vec::with_capacity(sounds.len());
        for (place, sound) in sounds.into_iter().enumerate() {
            fresh.push(self.entry(sound, last.unwrap_or(0) + place));
        }
        if self.shuffle {
            shuffle(&mut fresh, random);
        }
        let ids = fresh.iter().map(|entry| entry.id).collect();
        let place = if next {
            self.upcoming()
        } else {
            self.entries.len()
        };
        self.entries.splice(place..place, fresh);
        let old = self.entries.len().saturating_sub(MOST).min(self.at);
        self.entries.drain(..old);
        self.at -= old;
        ids
    }

    /// Takes other sounds instead, starting with the one at `first`.
    pub fn replace(&mut self, sounds: Vec<Id>, first: Option<usize>, random: Random) {
        self.entries.clear();
        (self.at, self.live, self.resume) = (0, false, 0.0);
        for (place, sound) in sounds.into_iter().enumerate() {
            let entry = self.entry(sound, place);
            self.entries.push(entry);
        }
        let first = first.filter(|first| *first < self.entries.len());
        if !self.shuffle {
            self.at = first.unwrap_or(0);
            return;
        }
        match first {
            Some(first) => {
                self.entries.swap(0, first);
                shuffle(&mut self.entries[1..], random);
            }
            None => shuffle(&mut self.entries, random),
        }
    }

    /// True if the entry whose turn it is was among them.
    pub fn remove(&mut self, ids: &[u64]) -> bool {
        let ids: HashSet<&u64> = ids.iter().collect();
        let is_out = |entry: &Entry| ids.contains(&entry.id);
        let current = self.current().is_some_and(is_out);
        let played = self.entries.iter().take(self.at);
        self.at -= played.filter(|entry| is_out(entry)).count();
        self.entries.retain(|entry| !is_out(entry));
        if current {
            (self.live, self.resume) = (false, 0.0);
        }
        current
    }

    /// Leaves only what plays right now.
    pub fn clear(&mut self) {
        let playing = self.current().filter(|_| self.live).cloned();
        self.entries = playing.into_iter().collect();
        self.at = 0;
        if !self.live {
            self.resume = 0.0;
        }
    }

    /// Moves entries that have yet to play, in the order given, in front of another one or to the end.
    pub fn move_before(&mut self, ids: &[u64], before: Option<u64>) {
        let from = self.upcoming();
        let coming = self.entries.split_off(from);
        let is_moved = |entry: &Entry| ids.contains(&entry.id);
        // The target may be one of the moved entries: aim for the next one that stays.
        let anchor = before
            .and_then(|before| coming.iter().position(|entry| entry.id == before))
            .and_then(|at| coming[at..].iter().find(|entry| !is_moved(entry)))
            .map(|entry| entry.id);
        let (mut moved, mut rest): (Vec<_>, Vec<_>) = coming.into_iter().partition(is_moved);
        moved.sort_by_key(|entry| ids.iter().position(|id| *id == entry.id));
        let at = anchor
            .and_then(|anchor| rest.iter().position(|entry| entry.id == anchor))
            .unwrap_or(rest.len());
        rest.splice(at..at, moved);
        self.entries.extend(rest);
        if !self.live {
            self.resume = 0.0;
        }
    }

    pub fn jump(&mut self, id: u64) -> bool {
        let place = self.entries.iter().position(|entry| entry.id == id);
        if let Some(place) = place {
            (self.at, self.resume) = (place, 0.0);
        }
        place.is_some()
    }

    /// Mixes what comes, or puts it back into the order it was added in. What has played stays.
    pub fn set_shuffle(&mut self, on: bool, random: Random) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        let from = self.upcoming();
        if on {
            for (place, entry) in self.entries.iter_mut().enumerate() {
                entry.order = place;
            }
            shuffle(&mut self.entries[from..], random);
        } else {
            self.entries[from..].sort_by_key(|entry| entry.order);
        }
        if !self.live {
            self.resume = 0.0;
        }
    }

    /// Back to the start. Shuffled again, but not so that `last` plays twice in a row.
    fn start_over(&mut self, last: Option<Id>, random: Random) {
        (self.at, self.resume) = (0, 0.0);
        if !self.shuffle {
            return;
        }
        shuffle(&mut self.entries, random);
        let is_last = |entry: &Entry| Some(&entry.sound) == last.as_ref();
        if self.entries.first().is_some_and(is_last) {
            let others = self.entries.iter().enumerate().filter(|(_, e)| !is_last(e));
            let others: Vec<usize> = others.map(|(place, _)| place).collect();
            if let Some(other) = others.get(random(others.len())) {
                self.entries.swap(0, *other);
            }
        }
    }

    /// Goes on to the next entry that can be played. False when there is none, and then the queue
    /// is through.
    pub fn advance(
        &mut self,
        by_hand: bool,
        can_play: impl Fn(&Entry) -> bool,
        random: Random,
    ) -> bool {
        self.resume = 0.0;
        let again = self.repeat == Repeat::One && !by_hand;
        if again && self.current().is_some_and(&can_play) {
            return true;
        }
        // Pressing "next" leaves a sound that repeats, and goes around rather than ending.
        let goes_around = match self.repeat {
            Repeat::Off => false,
            Repeat::All => true,
            Repeat::One => by_hand,
        };
        let last = self.current().map(|entry| entry.sound.clone());
        // Twice, because going around may shuffle those already seen in front of the others.
        for _ in 0..self.entries.len() * 2 {
            self.at += 1;
            if self.at >= self.entries.len() {
                if !goes_around {
                    break;
                }
                self.start_over(last.clone(), random);
            }
            if self.current().is_some_and(&can_play) {
                return true;
            }
        }
        self.at = self.entries.len();
        false
    }

    /// Makes sure that the entry whose turn it is can be played. After the end it starts over.
    pub fn settle(&mut self, can_play: impl Fn(&Entry) -> bool, random: Random) -> bool {
        if self.at >= self.entries.len() {
            let last = self.entries.last().map(|entry| entry.sound.clone());
            self.start_over(last, random);
        }
        self.current().is_some_and(&can_play) || self.advance(true, can_play, random)
    }

    /// Back to the nearest earlier entry that can be played. False if there is none.
    pub fn go_back(&mut self, can_play: impl Fn(&Entry) -> bool) -> bool {
        let earlier = self.entries[..self.at].iter().rposition(can_play);
        if let Some(earlier) = earlier {
            (self.at, self.resume) = (earlier, 0.0);
        }
        earlier.is_some()
    }

    /// What follows when the current entry ends by itself. After going around with shuffle on it
    /// may turn out to be another one.
    pub fn following(&self, can_play: impl Fn(&Entry) -> bool) -> Option<&Entry> {
        let (played, coming) = self.entries.split_at(self.upcoming());
        let around: &[Entry] = match self.repeat {
            Repeat::One => return self.current().filter(|entry| can_play(entry)),
            Repeat::All => played,
            Repeat::Off => &[],
        };
        coming.iter().chain(around).find(|entry| can_play(entry))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_below;

    fn queue(sounds: &str) -> Queue {
        let mut queue = Queue::default();
        queue.add(letters(sounds), false, random_below);
        queue
    }

    fn letters(sounds: &str) -> Vec<Id> {
        sounds.chars().map(String::from).collect()
    }

    fn order(queue: &Queue) -> String {
        queue.entries.iter().map(|e| e.sound.as_str()).collect()
    }

    fn id(queue: &Queue, sound: &str) -> u64 {
        queue.entries.iter().find(|e| e.sound == sound).unwrap().id
    }

    fn any(_: &Entry) -> bool {
        true
    }

    /// Plays by itself until it stops, or for `most` turns.
    fn listen(queue: &mut Queue, most: usize, can_play: fn(&Entry) -> bool) -> String {
        let mut heard = String::new();
        let mut on = queue.settle(can_play, random_below);
        while on && heard.len() < most {
            queue.live = true;
            heard += &queue.current().unwrap().sound;
            on = queue.advance(false, can_play, random_below);
        }
        queue.live = false;
        heard
    }

    fn sorted(text: &str) -> String {
        let mut letters: Vec<char> = text.chars().collect();
        letters.sort();
        letters.into_iter().collect()
    }

    #[test]
    fn plays_everything_once_and_starts_over_when_asked() {
        let mut queue = queue("abc");
        assert_eq!(listen(&mut queue, 9, any), "abc");
        assert_eq!(queue.at, 3);
        // Something new comes first after the end, not what was heard already.
        queue.add(letters("d"), false, random_below);
        assert_eq!(listen(&mut queue, 9, any), "d");
        assert_eq!(listen(&mut queue, 9, any), "abcd");
    }

    #[test]
    fn repeats_all_or_one() {
        let mut queue = queue("abc");
        queue.repeat = Repeat::All;
        assert_eq!(listen(&mut queue, 7, any), "abcabca");
        queue.jump(3);
        queue.repeat = Repeat::One;
        assert_eq!(listen(&mut queue, 4, any), "cccc");
        // By hand it leaves the sound, and goes around.
        assert!(queue.advance(true, any, random_below));
        assert_eq!(queue.current().unwrap().sound, "a");
    }

    #[test]
    fn broken_sounds_are_passed_over_and_never_spin() {
        let fine = |entry: &Entry| entry.sound != "x";
        let mut some = queue("xaxxbx");
        assert_eq!(listen(&mut some, 9, fine), "ab");
        some.repeat = Repeat::All;
        assert_eq!(listen(&mut some, 5, fine), "ababa");

        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            let mut none = queue("xxx");
            none.repeat = repeat;
            assert_eq!(listen(&mut none, 9, fine), "");
            assert_eq!(none.at, 3);
        }
        for _ in 0..50 {
            let mut one = queue("axx");
            (one.repeat, one.shuffle) = (Repeat::All, true);
            assert_eq!(listen(&mut one, 4, fine), "aaaa");
        }
        let mut empty = Queue::default();
        assert!(!empty.settle(any, random_below) && !empty.advance(true, any, random_below));
    }

    #[test]
    fn shuffles_what_comes_without_repeats() {
        for _ in 0..50 {
            let mut queue = queue("abcdefgh");
            queue.advance(true, any, random_below);
            queue.live = true;
            queue.set_shuffle(true, random_below);
            assert!(order(&queue).starts_with("ab"));
            queue.repeat = Repeat::All;
            queue.jump(1);
            let heard = listen(&mut queue, 24, any);
            for round in [&heard[..8], &heard[8..16], &heard[16..]] {
                assert_eq!(sorted(round), "abcdefgh");
            }
            let twice = heard.as_bytes().windows(2).any(|pair| pair[0] == pair[1]);
            assert!(!twice, "{heard}");
        }
    }

    #[test]
    fn unshuffling_brings_the_order_back() {
        let mut queue = queue("abcdef");
        queue.set_shuffle(true, random_below);
        queue.add(letters("gh"), false, random_below);
        queue.set_shuffle(false, random_below);
        assert_eq!(order(&queue), "abcdefgh");
        // An order made by hand is the one that counts.
        let (moved, before) = (id(&queue, "h"), id(&queue, "b"));
        queue.move_before(&[moved], Some(before));
        queue.set_shuffle(true, random_below);
        queue.set_shuffle(false, random_below);
        assert_eq!(order(&queue), "ahbcdefg");
    }

    #[test]
    fn adds_next_or_at_the_end() {
        let mut queue = queue("abc");
        queue.add(letters("x"), true, random_below);
        assert_eq!(order(&queue), "xabc");
        queue.live = true;
        queue.add(letters("yz"), true, random_below);
        assert_eq!(order(&queue), "xyzabc");
        // The same sound again is another entry.
        queue.add(letters("x"), false, random_below);
        let ids: HashSet<u64> = queue.entries.iter().map(|entry| entry.id).collect();
        assert_eq!(ids.len(), 7);
    }

    #[test]
    fn moves_only_what_has_yet_to_play() {
        let mut queue = queue("abcde");
        queue.jump(2);
        queue.live = true;
        let [a, b, c, d, e] = ["a", "b", "c", "d", "e"].map(|sound| id(&queue, sound));
        queue.move_before(&[e, a, b], Some(c));
        assert_eq!(order(&queue), "abecd");
        queue.move_before(&[e, d], Some(e));
        assert_eq!(order(&queue), "abedc");
        queue.move_before(&[e], None);
        assert_eq!(order(&queue), "abdce");
        assert_eq!(queue.at, 1);
    }

    #[test]
    fn removes_around_the_current_entry() {
        let mut queue = queue("abcde");
        queue.jump(3);
        queue.live = true;
        let [a, c, d] = ["a", "c", "d"].map(|sound| id(&queue, sound));
        assert!(!queue.remove(&[a, d]));
        assert_eq!((order(&queue).as_str(), queue.at), ("bce", 1));
        assert!(queue.remove(&[c]));
        assert_eq!(queue.current().unwrap().sound, "e");
        assert!(!queue.live);
        queue.live = true;
        queue.clear();
        assert_eq!(order(&queue), "e");
        queue.live = false;
        queue.clear();
        assert!(queue.entries.is_empty());
    }

    #[test]
    fn replaces_and_starts_where_asked() {
        let mut queue = queue("xyz");
        queue.replace(letters("abcd"), Some(2), random_below);
        assert_eq!(listen(&mut queue, 9, any), "cd");
        queue.shuffle = true;
        queue.replace(letters("abcd"), Some(2), random_below);
        let heard = listen(&mut queue, 9, any);
        assert!(heard.starts_with('c') && sorted(&heard) == "abcd");
    }

    #[test]
    fn goes_back_past_broken_sounds() {
        let mut queue = queue("axb");
        assert!(!queue.go_back(any));
        listen(&mut queue, 9, any);
        assert!(queue.go_back(any));
        assert_eq!(queue.current().unwrap().sound, "b");
        assert!(queue.go_back(|entry| entry.sound != "x"));
        assert_eq!(queue.current().unwrap().sound, "a");
    }

    #[test]
    fn knows_what_follows() {
        let mut queue = queue("abx");
        queue.live = true;
        let fine = |entry: &Entry| entry.sound != "x";
        let following = |queue: &Queue| queue.following(fine).map(|entry| entry.sound.clone());
        assert_eq!(following(&queue).as_deref(), Some("b"));
        queue.at = 1;
        assert_eq!(following(&queue), None);
        queue.repeat = Repeat::All;
        assert_eq!(following(&queue).as_deref(), Some("a"));
        queue.repeat = Repeat::One;
        assert_eq!(following(&queue).as_deref(), Some("b"));
    }

    #[test]
    fn short_sounds_overlap_less() {
        assert_eq!(overlap(5.0, 120.0, 60.0), 5.0);
        assert_eq!(overlap(5.0, 120.0, 3.0), 1.5);
        assert_eq!(overlap(12.0, 0.6, 60.0), 0.3);
        assert_eq!(overlap(5.0, 0.08, 60.0), 0.0);
        assert_eq!(overlap(0.0, 10.0, 10.0), 0.0);
    }

    #[test]
    fn notices_sounds_that_nobody_can_hear() {
        assert!(too_soon(0.0, 2.0) && too_soon(1.5, 30.0));
        assert!(!too_soon(0.4, 0.4) && !too_soon(29.8, 30.0));
    }

    #[test]
    fn survives_a_restart_without_the_sounds_that_are_gone() {
        let mut queue = queue("abcb");
        queue.jump(3);
        (queue.live, queue.resume, queue.between) = (true, 41.5, 99.0);
        let text = serde_json::to_string(&queue).unwrap();
        let read = || serde_json::from_str::<Queue>(&text).unwrap();
        let same = read().ready(&HashSet::from(["a", "b", "c"]));
        assert_eq!((same.at, same.live, same.resume), (2, false, 41.5));
        assert_eq!(same.between, WIDEST);
        let mut fewer = read().ready(&HashSet::from(["b"]));
        assert_eq!(
            (order(&fewer).as_str(), fewer.at, fewer.resume),
            ("bb", 1, 0.0)
        );
        fewer.add(letters("d"), false, random_below);
        assert_eq!(fewer.entries[2].id, 5);
        assert_eq!(
            serde_json::from_str::<Queue>("{}").unwrap(),
            Queue::default()
        );
    }
}
