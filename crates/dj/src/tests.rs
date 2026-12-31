//! Mixes made without a sound card. The left ear hears one song and the right ear the other, so
//! that what they do can be told apart.

use crate::{
    rig::Rig, Action, DropKind, Effect, Frame, Grid, Key, Look, Section, State, Style, Track,
    BLOCK, DROPS, EFFECTS, PARTS, STYLES,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering::Relaxed},
        Arc,
    },
};
use yapdeck_studio::{Pcm, Store};

const RATE: f64 = 48_000.0;

/// Counts what is asked of the system while sound is made, because it may keep us waiting.
struct Watched;

thread_local! {
    static IS_MAKING: Cell<bool> = const { Cell::new(false) };
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    if IS_MAKING.get() {
        ASKED.set(ASKED.get() + 1);
    }
}

unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        count();
        System.dealloc(memory, layout);
    }
}

#[global_allocator]
static WATCHED: Watched = Watched;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "yapdeck-dj-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Relaxed)
        );
        Self(std::env::temp_dir().join(name))
    }

    fn pcm(&self, name: &str, seconds: f64, sound: impl Fn(usize) -> Frame) -> Arc<Pcm> {
        let store = Store::new(self.0.clone()).unwrap();
        let audio: Vec<Frame> = (0..(seconds * RATE) as usize).map(sound).collect();
        store.write(name, |writer| writer.push(&audio)).unwrap()
    }

    /// A kick on every beat, in one ear. The first beat is at 0.5 seconds.
    fn kicks(&self, name: &str, bpm: f64, seconds: f64, ear: usize) -> Arc<Track> {
        let period = 60.0 / bpm * RATE;
        let pcm = self.pcm(name, seconds, |n| {
            let since = (n as f64 - 0.5 * RATE).rem_euclid(period) / RATE;
            let mut frame = [0.0; 2];
            if n as f64 >= 0.5 * RATE {
                let rise = (since / 0.001).min(1.0);
                let kick = (since * 120.0 * std::f64::consts::TAU).sin() * (-since * 40.0).exp();
                frame[ear] = (kick * rise * 0.5) as f32;
            }
            frame
        });
        let count = ((seconds - 0.5) * bpm / 60.0) as usize;
        let beats: Vec<f32> = (0..count)
            .map(|n| (0.5 + n as f64 * 60.0 / bpm) as f32)
            .collect();
        let mut track = Track::new(
            name.into(),
            name.into(),
            pcm,
            Grid::new(&beats, 0, bpm as f32),
        );
        track.start = 0.5;
        track.key = Some(Key {
            tonic: 0,
            minor: false,
        });
        let bar = 240.0 / bpm;
        track.sections = (0..(seconds / bar / 8.0) as usize)
            .map(|n| Section {
                from: 0.5 + n as f64 * 8.0 * bar,
                to: 0.5 + (n + 1) as f64 * 8.0 * bar,
                energy: if n % 3 == 2 { 1.0 } else { 0.6 },
                voice: 0.5,
                ..Section::default()
            })
            .collect();
        Arc::new(track)
    }

    /// A song whose parts can be told apart by ear: kicks at 120 Hz, a bass, a voice and a chord
    /// with a note each. They play all the time, but the voice rests in every third part.
    fn split(&self, name: &str, bpm: f64, seconds: f64, notes: [f64; 3], tonic: u8) -> Arc<Track> {
        self.split_after(name, bpm, seconds, notes, tonic, 0)
    }

    /// The same with an intro of some beats that has neither drums nor bass.
    fn split_after(
        &self,
        name: &str,
        bpm: f64,
        seconds: f64,
        notes: [f64; 3],
        tonic: u8,
        intro: usize,
    ) -> Arc<Track> {
        let begins = 0.5 + intro as f64 * 60.0 / bpm;
        let period = 60.0 / bpm * RATE;
        let bar = 240.0 / bpm;
        let part_of = move |n: usize| ((n as f64 / RATE - 0.5) / bar / 8.0).max(0.0) as usize;
        let tone = |n: usize, hertz: f64| {
            (n as f64 / RATE * hertz * std::f64::consts::TAU).sin() as f32 * 0.12
        };
        let sound = |part: usize, n: usize| -> Frame {
            let level = match part {
                1 | 2 if (n as f64) < begins * RATE => 0.0,
                0 if part_of(n) % 3 == 0 => 0.0,
                0 => tone(n, notes[1]),
                1 => {
                    let since = (n as f64 - 0.5 * RATE).rem_euclid(period) / RATE;
                    let rise = (since / 0.001).min(1.0);
                    let kick = (since * 120.0 * std::f64::consts::TAU).sin();
                    let click = (since * 4000.0 * std::f64::consts::TAU).sin();
                    let click = click * (-since * 600.0).exp() * 0.3;
                    ((kick * (-since * 40.0).exp() * 0.4 + click) * rise) as f32
                }
                2 => tone(n, notes[0]) * 1.4,
                _ => tone(n, notes[2]),
            };
            let level = if (n as f64) < 0.5 * RATE { 0.0 } else { level };
            [level; 2]
        };
        let pcm = self.pcm(name, seconds, |n| {
            let sum = (0..PARTS).map(|part| sound(part, n)[0]).sum::<f32>();
            [sum; 2]
        });
        let stems = std::array::from_fn(|part| {
            self.pcm(&format!("{name}-{part}"), seconds, |n| sound(part, n))
        });
        let count = ((seconds - 0.5) * bpm / 60.0) as usize;
        let beats: Vec<f32> = (0..count)
            .map(|n| (0.5 + n as f64 * 60.0 / bpm) as f32)
            .collect();
        let grid = Grid::new(&beats, 0, bpm as f32);
        let mut track = Track::new(name.into(), name.into(), pcm, grid);
        track.start = 0.5;
        track.key = Some(Key {
            tonic,
            minor: false,
        });
        track.sections = (0..(seconds / bar / 8.0) as usize)
            .map(|n| Section {
                from: 0.5 + n as f64 * 8.0 * bar,
                to: 0.5 + (n + 1) as f64 * 8.0 * bar,
                energy: if n % 3 == 2 { 1.0 } else { 0.7 },
                voice: if n % 3 == 0 { 0.0 } else { 0.8 },
                ..Section::default()
            })
            .collect();
        assert!(track.stems.set(stems).is_ok());
        track.warm();
        Arc::new(track)
    }

    fn sine(&self, name: &str, hertz: f64, seconds: f64) -> Arc<Track> {
        let pcm = self.pcm(name, seconds, |n| {
            [(n as f64 / RATE * hertz * std::f64::consts::TAU).sin() as f32 * 0.4; 2]
        });
        let beats: Vec<f32> = (0..(seconds * 2.0) as usize)
            .map(|n| n as f32 / 2.0)
            .collect();
        Arc::new(Track::new(
            name.into(),
            name.into(),
            pcm,
            Grid::new(&beats, 0, 120.0),
        ))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(rig: &mut Rig, seconds: f64) -> Vec<Frame> {
    let mut all = Vec::new();
    let (mut main, mut ears) = ([[0.0; 2]; BLOCK], [[0.0; 2]; BLOCK]);
    for _ in 0..(seconds * RATE) as usize / BLOCK {
        IS_MAKING.set(true);
        rig.render(&mut main, &mut ears);
        IS_MAKING.set(false);
        all.extend_from_slice(&main);
    }
    assert!(all
        .iter()
        .flatten()
        .all(|x| x.is_finite() && x.abs() <= 1.0));
    all
}

/// How much there is of a tone.
fn tone_in(audio: &[Frame], hertz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    let count = audio.len() as f64;
    for (n, frame) in audio.iter().enumerate() {
        let turn = n as f64 / RATE * hertz * std::f64::consts::TAU;
        // Softly in and out, so that neighbours do not get in the way.
        let window = 1.0 - (n as f64 / count * std::f64::consts::TAU).cos();
        re += f64::from(frame[0]) * window * turn.cos();
        im += f64::from(frame[0]) * window * turn.sin();
    }
    2.0 * re.hypot(im) / count
}

fn rms(audio: &[Frame]) -> f64 {
    let power = audio.iter().flatten().map(|x| f64::from(x * x));
    (power.sum::<f64>() / (audio.len() * 2) as f64).sqrt()
}

/// Longest time without a sound, in milliseconds.
fn longest_silence(audio: &[Frame]) -> usize {
    let mut longest = (0, 0);
    for part in audio.chunks(480) {
        let peak = part.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()));
        let now = if peak < 0.01 { longest.1 + 10 } else { 0 };
        longest = (longest.0.max(now), now);
    }
    longest.0
}

/// The moments, in milliseconds, at which kicks begin in one ear.
fn kicks_in(audio: &[Frame], ear: usize) -> Vec<f64> {
    let mut found: Vec<f64> = Vec::new();
    let mut quiet = 0;
    for (n, frame) in audio.iter().enumerate() {
        if frame[ear].abs() > 0.05 {
            if quiet > 2400 {
                found.push(n as f64 / 48.0);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    found
}

/// The moments, in milliseconds, at which kicks begin that have something bright in their first
/// moment. Tones that go on all the time do not get in the way.
fn clicks_in(audio: &[Frame]) -> Vec<f64> {
    let mut found: Vec<f64> = Vec::new();
    for (n, w) in audio.windows(3).enumerate() {
        let at = n as f64 / 48.0;
        let bend = (w[0][0] - 2.0 * w[1][0] + w[2][0]).abs();
        if bend > 0.02 && found.last().is_none_or(|last| at > last + 60.0) {
            found.push(at);
        }
    }
    found
}

/// How far the kicks of the right ear are from those of the left one, at worst.
fn apart(audio: &[Frame]) -> f64 {
    let (left, right) = (kicks_in(audio, 0), kicks_in(audio, 1));
    assert!(
        left.len() > 4 && right.len() > 4,
        "{} and {}",
        left.len(),
        right.len()
    );
    let distance = |at: &f64| left.iter().map(|l| (l - at).abs()).fold(f64::MAX, f64::min);
    right[1..right.len() - 1]
        .iter()
        .map(distance)
        .fold(0.0, f64::max)
}

/// How far the kicks of the right ear are from the pulse that the left one began with, at worst.
fn off_the_pulse(audio: &[Frame], bpm: f64) -> f64 {
    let (left, right) = (kicks_in(audio, 0), kicks_in(audio, 1));
    assert!(
        left.len() > 4 && right.len() > 4,
        "{} and {}",
        left.len(),
        right.len()
    );
    let beats = |at: &f64| (at - left[1]) * bpm / 60_000.0;
    let off = |at: &f64| (beats(at) - beats(at).round()).abs() * 60_000.0 / bpm;
    right[1..].iter().map(off).fold(0.0, f64::max)
}

/// The strongest bend in the wave. A click has a much stronger one than a low tone.
fn sharpest(audio: &[Frame]) -> f32 {
    let bend = |w: &[Frame]| (w[0][0] - 2.0 * w[1][0] + w[2][0]).abs();
    audio.windows(3).map(bend).fold(0.0, f32::max)
}

fn both(folder: &Folder, a: f64, b: f64, seconds: f64) -> Rig {
    let mut rig = Rig::new();
    rig.load(0, folder.kicks("a", a, seconds, 0));
    rig.load(1, folder.kicks("b", b, seconds, 1));
    rig
}

#[test]
fn synced_decks_stay_on_the_beat() {
    for (a, b, lock) in [
        (120.0, 126.0, true),
        (128.0, 121.0, false),
        (90.0, 178.0, true),
    ] {
        let folder = Folder::new();
        let mut rig = both(&folder, a, b, 40.0);
        rig.act(Action::Lock { deck: 1, on: lock });
        rig.act(Action::Play { deck: 0 });
        run(&mut rig, 3.3);
        rig.act(Action::Play { deck: 1 });
        run(&mut rig, 1.0);
        let audio = run(&mut rig, 12.0);
        if b > 170.0 {
            // Two of the fast one for each of the slow one.
            let (left, right) = (kicks_in(&audio, 0), kicks_in(&audio, 1));
            for at in &left[1..left.len() - 1] {
                let off = right
                    .iter()
                    .map(|r| (r - at).abs())
                    .fold(f64::MAX, f64::min);
                assert!(off < 3.0, "{a} and {b}: {off:.1} ms");
            }
        } else {
            let off = apart(&audio);
            assert!(off < 3.0, "{a} and {b}: {off:.1} ms");
        }
    }
}

#[test]
fn a_new_tempo_takes_the_other_deck_along() {
    let folder = Folder::new();
    let mut rig = both(&folder, 120.0, 124.0, 60.0);
    rig.act(Action::Play { deck: 0 });
    rig.act(Action::Play { deck: 1 });
    run(&mut rig, 2.0);
    rig.act(Action::Tempo {
        deck: 0,
        value: 1.06,
    });
    run(&mut rig, 3.0);
    let audio = run(&mut rig, 10.0);
    let off = apart(&audio);
    assert!(off < 3.0, "{off:.1} ms");
    let kicks = kicks_in(&audio, 0);
    let period = (kicks[10] - kicks[0]) / 10.0;
    assert!((period - 500.0 / 1.06).abs() < 1.0, "{period}");
}

#[test]
fn loops_and_jumps_keep_the_beat() {
    let folder = Folder::new();
    let mut rig = both(&folder, 120.0, 120.0, 60.0);
    rig.act(Action::Play { deck: 0 });
    rig.act(Action::Play { deck: 1 });
    run(&mut rig, 4.1);
    rig.act(Action::Loop {
        deck: 1,
        beats: Some(4.0),
    });
    let audio = run(&mut rig, 9.0);
    assert!(apart(&audio) < 2.0, "{}", apart(&audio));
    assert_eq!(kicks_in(&audio, 1).len(), kicks_in(&audio, 0).len());
    rig.act(Action::Loop {
        deck: 1,
        beats: None,
    });
    rig.act(Action::Skip {
        deck: 1,
        beats: 16.0,
    });
    run(&mut rig, 0.7);
    rig.act(Action::Roll {
        deck: 1,
        beats: Some(0.5),
    });
    run(&mut rig, 1.3);
    rig.act(Action::Roll {
        deck: 1,
        beats: None,
    });
    run(&mut rig, 0.3);
    let audio = run(&mut rig, 6.0);
    assert!(apart(&audio) < 2.0, "{}", apart(&audio));
}

#[test]
fn nothing_clicks() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.sine("s", 110.0, 60.0));
    let still = {
        rig.act(Action::Play { deck: 0 });
        run(&mut rig, 0.5);
        sharpest(&run(&mut rig, 1.0))
    };
    let seek = |at| Action::Seek { deck: 0, at };
    let steps = [
        ("jump", seek(20.123)),
        (
            "loop",
            Action::Loop {
                deck: 0,
                beats: Some(0.5),
            },
        ),
        (
            "shorter loop",
            Action::LoopSize {
                deck: 0,
                beats: 0.125,
            },
        ),
        (
            "loop off",
            Action::Loop {
                deck: 0,
                beats: None,
            },
        ),
        (
            "tempo",
            Action::Tempo {
                deck: 0,
                value: 1.08,
            },
        ),
        ("jump while stretched", seek(5.0)),
        (
            "loop while stretched",
            Action::Loop {
                deck: 0,
                beats: Some(1.0),
            },
        ),
        (
            "loop off while stretched",
            Action::Loop {
                deck: 0,
                beats: None,
            },
        ),
        ("record", Action::Lock { deck: 0, on: false }),
        (
            "own tempo",
            Action::Tempo {
                deck: 0,
                value: 1.0,
            },
        ),
        (
            "bass off",
            Action::Band {
                deck: 0,
                band: 0,
                value: 0.0,
            },
        ),
        (
            "bass on",
            Action::Band {
                deck: 0,
                band: 0,
                value: 1.0,
            },
        ),
        ("fader", Action::Fader { value: 1.0 }),
        ("fader back", Action::Fader { value: 0.0 }),
        ("pause", Action::Pause { deck: 0 }),
        ("play", Action::Play { deck: 0 }),
        ("brake", Action::Brake { deck: 0 }),
        ("again", Action::Play { deck: 0 }),
        ("reverse", Action::Reverse { deck: 0, on: true }),
        ("forwards", Action::Reverse { deck: 0, on: false }),
        (
            "filter",
            Action::Sweep {
                deck: 0,
                value: 0.4,
            },
        ),
        (
            "filter off",
            Action::Sweep {
                deck: 0,
                value: 0.0,
            },
        ),
    ];
    for (name, action) in steps {
        rig.act(action);
        let bend = sharpest(&run(&mut rig, 1.5));
        assert!(bend < still * 6.0 + 0.002, "{name}: {bend} against {still}");
    }
}

#[test]
fn a_hand_moves_the_record() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.sine("s", 220.0, 60.0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 5.0);
    rig.act(Action::Touch { deck: 0 });
    run(&mut rig, 0.3);
    let held = rig.state().decks[0].at;
    run(&mut rig, 0.3);
    assert!(
        (rig.state().decks[0].at - held).abs() < 0.001,
        "the hand holds it still"
    );
    for _ in 0..30 {
        rig.act(Action::Drag { deck: 0, by: -0.02 });
        run(&mut rig, 0.01);
    }
    run(&mut rig, 0.2);
    let back = rig.state().decks[0].at;
    assert!((held - back - 0.6).abs() < 0.02, "{}", held - back);
    // It goes on where it would have been.
    rig.act(Action::LetGo {
        deck: 0,
        slip: true,
        speed: None,
    });
    run(&mut rig, 0.1);
    let at = rig.state().decks[0].at;
    assert!((at - 6.2).abs() < 0.08, "{at}");
}

#[test]
fn tricks_end_where_the_song_would_have_been() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.kicks("a", 120.0, 60.0, 0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 5.0);
    let begun = rig.state().decks[0].at;
    rig.act(Action::Reverse { deck: 0, on: true });
    run(&mut rig, 1.0);
    let back = rig.state().decks[0].at;
    assert!((begun - back - 1.0).abs() < 0.06, "{begun} {back}");
    rig.act(Action::Reverse { deck: 0, on: false });
    run(&mut rig, 0.5);
    let at = rig.state().decks[0].at;
    assert!((at - begun - 1.5).abs() < 0.06, "{begun} {at}");

    rig.act(Action::Scratch { deck: 0, on: true });
    for _ in 0..20 {
        run(&mut rig, 0.05);
        let now = rig.state().decks[0].at;
        assert!((now - at).abs() < 0.6, "{at} {now}");
    }
    rig.act(Action::Scratch { deck: 0, on: false });
    run(&mut rig, 0.5);
    let end = rig.state().decks[0].at;
    assert!((end - at - 1.5).abs() < 0.06, "{at} {end}");

    // Stopping in the middle of one leaves nothing behind.
    rig.act(Action::Reverse { deck: 0, on: true });
    run(&mut rig, 0.2);
    rig.act(Action::Pause { deck: 0 });
    rig.act(Action::Reverse { deck: 0, on: false });
    run(&mut rig, 0.2);
    let state = rig.state();
    assert!(!state.decks[0].playing && state.decks[0].ghost.is_none());
}

#[test]
fn every_way_into_the_next_song_works() {
    let folder = Folder::new();
    let songs = [
        folder.kicks("a", 124.0, 80.0, 0),
        folder.kicks("b", 120.0, 80.0, 1),
    ];
    for style in STYLES {
        let mut rig = Rig::new();
        rig.load(0, songs[0].clone());
        rig.load(1, songs[1].clone());
        rig.act(Action::Fader { value: 0.0 });
        rig.act(Action::Play { deck: 0 });
        run(&mut rig, 6.0);
        rig.act(Action::Mix {
            style: Some(style),
            beats: None,
            to: None,
        });
        rig.extras.is_muted = true;
        let mut audio = Vec::new();
        for _ in 0..45 {
            audio.extend(run(&mut rig, 1.0));
            if rig.state().blend.is_none() {
                break;
            }
        }
        let state = rig.state();
        assert!(state.blend.is_none(), "{style:?} never ends");
        assert!(
            !state.decks[0].playing && state.decks[1].playing,
            "{style:?}"
        );
        assert_eq!(state.fader, 1.0);
        if style.overlaps() {
            let off = off_the_pulse(&audio[..audio.len() - 48_000], 124.0);
            assert!(off < 5.0, "{style:?}: {off:.1} ms");
        }
        // Kicks leave gaps of their own. Beyond that it is a breath, and never more than a beat of it
        // while both play.
        let longest = longest_silence(&audio);
        let most = if style.overlaps() { 1250 } else { 2000 };
        assert!(longest < most, "{style:?}: silent for {longest} ms");
        // Everything is back in its place.
        for deck in &state.decks {
            assert_eq!(deck.bands, [1.0; 3], "{style:?}");
            assert_eq!(deck.sweep, 0.0);
        }
        // And later the song is back at its own tempo.
        run(&mut rig, 28.0);
        assert!((rig.state().decks[1].tempo - 1.0).abs() < 1e-6, "{style:?}");
    }
}

#[test]
fn a_bass_never_leaves_before_the_next_one_is_there() {
    let folder = Folder::new();
    let old = folder.split("old", 120.0, 110.0, [55.0, 440.0, 660.0], 9);
    for (name, intro) in [("short", 24), ("long", 48), ("endless", 120)] {
        let new = folder.split_after(name, 120.0, 110.0, [73.0, 550.0, 880.0], 9, intro);
        for style in [Style::Smooth, Style::Filter, Style::Singer] {
            let mut rig = Rig::new();
            rig.load(0, old.clone());
            rig.load(1, new.clone());
            rig.act(Action::Fader { value: 0.0 });
            rig.act(Action::Play { deck: 0 });
            run(&mut rig, 20.0);
            rig.act(Action::Mix {
                style: Some(style),
                beats: None,
                to: None,
            });
            let mut without = 0;
            while rig.state().blend.is_some() {
                let beat = run(&mut rig, 0.5);
                let bass = tone_in(&beat, 55.0) + tone_in(&beat, 73.0);
                without += usize::from(bass < 0.03);
            }
            // Nobody can wait for one that comes after a minute, but the old one gives its best.
            let most = if intro == 120 {
                style.beats() as usize / 3
            } else {
                1
            };
            assert!(without <= most, "{style:?} {name}: {without} beats without");
        }
    }
}

#[test]
fn a_big_moment_brings_a_song_at_its_own_tempo() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.split("old", 120.0, 60.0, [55.0, 440.0, 660.0], 9));
    rig.load(1, folder.split("new", 100.0, 60.0, [73.0, 550.0, 880.0], 9));
    rig.act(Action::Fader { value: 0.0 });
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 1.0);
    rig.act(Action::Mix {
        style: Some(Style::Epic),
        beats: None,
        to: None,
    });
    while rig.state().blend.is_some() {
        run(&mut rig, 0.02);
    }
    let speed = rig.state().decks[1].speed;
    assert!((speed - 1.0).abs() < 1e-6, "{speed}");
}

#[test]
fn a_song_without_a_singer_has_something_else_to_say() {
    let folder = Folder::new();
    let old = folder.split("old", 120.0, 60.0, [55.0, 440.0, 660.0], 9);
    let new = folder.split("new", 120.0, 60.0, [73.0, 550.0, 880.0], 9);
    for style in [Style::Acapella, Style::Singer] {
        let mut rig = Rig::new();
        rig.load(0, old.clone());
        rig.load(1, new.clone());
        rig.act(Action::Fader { value: 0.0 });
        rig.act(Action::Play { deck: 0 });
        run(&mut rig, 0.2);
        rig.act(Action::Mix {
            style: Some(style),
            beats: Some(14.0),
            to: None,
        });
        rig.extras.is_muted = true;
        // Nobody sings in the first part of the old one.
        let (mut quiet, mut beats) = (0, 0);
        while rig.state().blend.is_some() {
            quiet += usize::from(rms(&run(&mut rig, 0.5)) < 0.03);
            beats += 1;
        }
        assert!(
            beats > 10 && quiet <= 1,
            "{style:?}: {quiet} of {beats} are silent"
        );
    }
}

#[test]
fn it_mixes_alone_from_song_to_song() {
    let folder = Folder::new();
    let songs = [
        folder.kicks("a", 124.0, 70.0, 0),
        folder.kicks("b", 128.0, 70.0, 1),
        folder.kicks("c", 118.0, 70.0, 0),
    ];
    let mut queue = songs.iter().cloned();
    let mut rig = Rig::new();
    rig.act(Action::Auto { on: true });
    let mut heard = Vec::new();
    for _ in 0..200 {
        run(&mut rig, 1.0);
        let state = rig.state();
        if let Some(deck) = state.auto.wants {
            match queue.next() {
                Some(song) => rig.load(deck, song),
                None if !rig.is_playing() => break,
                None => {}
            }
        }
        for deck in state.decks.iter().filter(|deck| deck.playing) {
            let name = deck.track.clone().unwrap_or_default();
            if !heard.contains(&name) {
                heard.push(name);
            }
        }
    }
    assert_eq!(heard, ["a", "b", "c"]);
}

fn press(rig: &mut Rig, down: bool, kind: Option<DropKind>) {
    rig.act(Action::Drop { down, kind });
}

#[test]
fn the_drop_lands_on_a_strong_part() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.kicks("a", 120.0, 70.0, 0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 5.0);
    press(&mut rig, true, None);
    run(&mut rig, 6.0);
    assert!(rig.state().tension.unwrap() > 0.8);
    press(&mut rig, false, None);
    run(&mut rig, 1.5);
    let state = rig.state();
    assert!(state.tension.is_none());
    let at = state.decks[0].at;
    assert!((32.5..34.0).contains(&at), "{at}");
    assert_eq!(state.decks[0].bands, [1.0; 3]);
}

#[test]
fn effects_start_and_stop_without_blowing_up() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.kicks("a", 128.0, 60.0, 0));
    rig.act(Action::Play { deck: 0 });
    for effect in EFFECTS {
        for (on, amount) in [(true, 1.0), (true, 0.2), (false, 0.2)] {
            rig.act(Action::Effect {
                deck: 0,
                effect,
                on: Some(on),
                amount: Some(amount),
            });
            run(&mut rig, 1.0);
        }
    }
    rig.act(Action::Effect {
        deck: 0,
        effect: Effect::Echo,
        on: Some(true),
        amount: Some(0.6),
    });
    run(&mut rig, 1.0);
    rig.stop();
    run(&mut rig, 15.0);
    assert!(!rig.is_busy(), "the echo dies away");
}

#[test]
fn pressing_play_is_never_silent() {
    let folder = Folder::new();
    let mut rig = both(&folder, 120.0, 126.0, 40.0);
    rig.act(Action::Fader { value: 1.0 });
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 0.5);
    assert_eq!(rig.state().fader, 0.0);
    // With both of them it is up to whoever holds the fader.
    rig.act(Action::Play { deck: 1 });
    run(&mut rig, 0.5);
    assert_eq!(rig.state().fader, 0.0);
}

/// Prints how much of a core the decks need at their worst.
#[test]
fn it_is_quick_enough() {
    let folder = Folder::new();
    for (count, most) in [(2, 0.6), (4, 0.9)] {
        let mut rig = Rig::new();
        rig.act(Action::Decks { count });
        for deck in 0..count {
            let bpm = 120.0 + 3.0 * deck as f64;
            let name = format!("{count}-{deck}");
            rig.load(
                deck,
                folder.split(&name, bpm, 30.0, [50.0, 700.0, 330.0], 0),
            );
            rig.act(Action::Play { deck });
            // One of its parts is turned down as well.
            rig.act(Action::Part {
                deck,
                part: 0,
                value: 0.5,
            });
            for effect in EFFECTS {
                rig.act(Action::Effect {
                    deck,
                    effect,
                    on: Some(true),
                    amount: Some(0.5),
                });
            }
        }
        rig.act(Action::Tempo {
            deck: 0,
            value: 1.03,
        });
        let begin = std::time::Instant::now();
        run(&mut rig, 10.0);
        let share = begin.elapsed().as_secs_f64() / 10.0;
        println!(
            "{count} decks with every effect: {:.1} % of a core",
            share * 100.0
        );
        assert!(share < most);
    }
}

/// Four songs that can be told apart by their notes, on four decks.
const NOTES: [[f64; 3]; 4] = [
    [44.0, 700.0, 320.0],
    [56.0, 860.0, 400.0],
    [70.0, 1040.0, 490.0],
    [86.0, 1230.0, 580.0],
];

fn four(folder: &Folder, tempos: [f64; 4], keys: [u8; 4]) -> Rig {
    let mut rig = Rig::new();
    rig.act(Action::Decks { count: 4 });
    for deck in 0..4 {
        let name = format!("song{deck}");
        let song = folder.split(&name, tempos[deck], 150.0, NOTES[deck], keys[deck]);
        rig.load(deck, song);
    }
    rig
}

/// Beats in which two songs have the same part at once, and how many songs are heard in all.
fn doubles(audio: &[Frame], beat: f64, part: usize, songs: &[usize]) -> usize {
    let beats = audio.chunks_exact((beat * RATE) as usize);
    let is_double = |beat: &&[Frame]| {
        let levels = songs.iter().map(|song| tone_in(beat, NOTES[*song][part]));
        levels.filter(|level| *level > 0.045).count() > 1
    };
    beats.filter(is_double).count()
}

#[test]
fn a_mix_of_split_songs_has_one_bass_and_one_voice() {
    let folder = Folder::new();
    let songs = [
        folder.split("a", 120.0, 100.0, NOTES[0], 0),
        folder.split("b", 120.0, 100.0, NOTES[3], 0),
    ];
    for style in STYLES.into_iter().filter(|style| style.overlaps()) {
        let mut rig = Rig::new();
        rig.load(0, songs[0].clone());
        rig.load(1, songs[1].clone());
        rig.act(Action::Fader { value: 0.0 });
        rig.act(Action::Play { deck: 0 });
        // From a part with a voice.
        rig.act(Action::Seek { deck: 0, at: 40.0 });
        run(&mut rig, 2.0);
        rig.act(Action::Mix {
            style: Some(style),
            beats: None,
            to: None,
        });
        let before = rms(&run(&mut rig, 1.0));
        let audio = run(&mut rig, 29.0);
        let bass = doubles(&audio, 0.5, 0, &[0, 3]);
        let voices = doubles(&audio, 0.5, 1, &[0, 3]);
        // While they change hands, for a beat at most each time.
        assert!(bass <= 4, "{style:?}: {bass} beats with two basses");
        assert!(voices <= 4, "{style:?}: {voices} beats with two voices");
        // Quiet for no longer than a breath.
        let mut quiet = 0;
        for beat in audio.chunks(24_000) {
            quiet = if rms(beat) < before * 0.3 {
                quiet + 1
            } else {
                0
            };
            assert!(quiet <= 2, "{style:?} has a hole");
        }
    }
}

#[test]
fn songs_on_the_same_side_mix_as_well() {
    let folder = Folder::new();
    let mut rig = four(&folder, [120.0, 124.0, 118.0, 122.0], [0; 4]);
    rig.act(Action::Play { deck: 0 });
    rig.act(Action::Fader { value: 0.0 });
    run(&mut rig, 3.0);
    // From A to C, which are both on the left.
    rig.act(Action::Mix {
        style: Some(Style::Smooth),
        beats: Some(16.0),
        to: Some(2),
    });
    let blend = rig.state().blend.unwrap();
    assert_eq!((blend.from, blend.to), (0, 2));
    let audio = run(&mut rig, 20.0);
    let state = rig.state();
    assert!(state.blend.is_none() && !state.decks[0].playing && state.decks[2].playing);
    assert!(longest_silence(&audio) < 700);
    let end = &audio[audio.len() - 48_000..];
    // Its tempo is still on the way home, so that a tone is only the same for a moment.
    let bass = [2, 0].map(|song: usize| {
        let moments = end.chunks(12_000);
        moments
            .map(|part| tone_in(part, NOTES[song][0]))
            .sum::<f64>()
            / 4.0
    });
    assert!(bass[0] > 0.08 && bass[1] < 0.02, "{bass:?}");
    assert!(rms(end) > 0.1, "{}", rms(end));
    // And from there without being told where to.
    rig.act(Action::Mix {
        style: None,
        beats: None,
        to: None,
    });
    let blend = rig.state().blend.unwrap();
    assert!(blend.from == 2 && [1, 3].contains(&blend.to), "{blend:?}");
}

#[test]
fn two_decks_are_all_there_is_until_somebody_asks_for_four() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    let song = folder.kicks("a", 120.0, 40.0, 0);
    rig.load(2, song.clone());
    assert!(rig.state().decks[2].track.is_none() && rig.decks.len() == 2);
    rig.act(Action::Play { deck: 3 });
    rig.act(Action::Decks { count: 4 });
    rig.load(2, song);
    rig.act(Action::Play { deck: 2 });
    run(&mut rig, 1.0);
    let state = rig.state();
    assert!(state.count == 4 && state.decks[2].playing && state.fader < 0.6);
    rig.act(Action::Decks { count: 2 });
    let audio = run(&mut rig, 1.0);
    assert!(rms(&audio[36_000..]) < 1e-4 && !rig.state().decks[2].playing);
}

#[test]
fn every_drop_builds_up_breathes_hits_and_lands() {
    let folder = Folder::new();
    let song = folder.kicks("a", 120.0, 120.0, 0);
    for kind in DROPS {
        let mut rig = Rig::new();
        rig.load(0, song.clone());
        rig.extras.is_muted = true;
        rig.act(Action::Play { deck: 0 });
        let mut audio = run(&mut rig, 3.0);
        press(&mut rig, true, Some(kind));
        audio.extend(run(&mut rig, 6.8));
        let state = rig.state();
        assert!(state.tension.unwrap() > 0.8 && state.landing.is_none());
        assert_eq!(state.drop_kind, kind);
        press(&mut rig, false, None);
        let mut landings = Vec::new();
        let mut hits = 0.0;
        for _ in 0..220 {
            audio.extend(run(&mut rig, 0.1));
            let state = rig.state();
            assert_eq!(
                state.decks[0].bands, [1.0; 3],
                "the knobs stay where they are"
            );
            landings.extend(state.landing);
            if state.landing.is_some() && hits == 0.0 {
                hits = audio.len() as f64 / RATE;
            }
        }
        // Up from nothing to the end, over eight bars.
        assert!(
            landings.windows(2).all(|pair| pair[1] >= pair[0]),
            "{kind:?}"
        );
        assert!(
            landings[0] < 0.05 && landings[landings.len() - 1] > 0.95,
            "{kind:?}"
        );
        assert!(
            (150..=172).contains(&landings.len()),
            "{kind:?}: {}",
            landings.len()
        );
        assert!(rig.state().landing.is_none());
        // The song went on in the strong part, right on the pulse it had before.
        let kicks = kicks_in(&audio, 0);
        let start = kicks[1];
        let from = hits * 1000.0 - 60.0;
        let after: Vec<_> = kicks.iter().filter(|at| **at > from).collect();
        assert!(after.len() > 30, "{kind:?}: {}", after.len());
        for at in &after {
            let beats = (*at - start) / 500.0;
            let off = (beats * 4.0 - (beats * 4.0).round()).abs() * 125.0;
            assert!(off < 4.0, "{kind:?}: {off:.1} ms off at {at}");
        }
        // And it was silent just before.
        let first = (after[0] * 48.0) as usize;
        let breath = &audio[first - 14_000..first - 1200];
        // Nothing, or the last word in an echo. Of two drops the first one comes before.
        let most = match kind {
            DropKind::Double | DropKind::Spin => 1.0,
            DropKind::Vocal | DropKind::Echo | DropKind::Gate => 0.05,
            _ => 0.012,
        };
        assert!(rms(breath) < most, "{kind:?}: {}", rms(breath));
        assert!(longest_silence(&audio[first..]) < 1100, "{kind:?}");
    }
}

#[test]
fn a_song_and_each_of_its_parts_can_be_five_times_as_loud() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.split("a", 120.0, 60.0, NOTES[0], 0));
    rig.extras.is_muted = true;
    // Quiet enough for all of it to fit.
    rig.act(Action::Master { value: 0.1 });
    rig.act(Action::Play { deck: 0 });
    let set = |rig: &mut Rig, part: Option<usize>, value: f32| {
        rig.act(match part {
            Some(part) => Action::Part {
                deck: 0,
                part,
                value,
            },
            None => Action::Volume { deck: 0, value },
        });
        run(rig, 0.3);
        let audio = run(rig, 1.0);
        [tone_in(&audio, NOTES[0][0]), tone_in(&audio, NOTES[0][2])]
    };
    let plain = set(&mut rig, None, 1.0);
    let loud = set(&mut rig, None, 5.0);
    for (now, before) in loud.iter().zip(plain) {
        assert!((now / before - 5.0).abs() < 0.1, "{now} {before}");
    }
    assert_eq!(rig.state().decks[0].volume, 5.0);
    set(&mut rig, None, 1.0);
    // Only the bass, and no further than that.
    let bass = set(&mut rig, Some(2), 9.0);
    assert!((bass[0] / plain[0] - 5.0).abs() < 0.1, "{bass:?} {plain:?}");
    assert!(
        (bass[1] / plain[1] - 1.0).abs() < 0.05,
        "{bass:?} {plain:?}"
    );
    // At its loudest it still fits.
    rig.act(Action::Master { value: 1.0 });
    set(&mut rig, None, 5.0);
    let audio = run(&mut rig, 2.0);
    assert!(audio.iter().flatten().all(|x| x.abs() < 1.0));
}

#[test]
fn a_drop_makes_more_of_the_song_and_then_gives_it_back() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.split("a", 120.0, 130.0, NOTES[0], 0));
    rig.act(Action::Play { deck: 0 });
    let plain = rms(&run(&mut rig, 4.0)[48_000..]);
    press(&mut rig, true, Some(DropKind::Snare));
    run(&mut rig, 6.0);
    press(&mut rig, false, None);
    run(&mut rig, 1.5);
    let high = rms(&run(&mut rig, 4.0));
    assert!(high > plain * 1.02, "{high} {plain}");
    // The calm part after it is only itself again.
    run(&mut rig, 16.0);
    assert!(rig.state().landing.is_none());
    let audio = run(&mut rig, 4.0);
    assert!(
        (rms(&audio) / plain - 1.0).abs() < 0.15,
        "{} {plain}",
        rms(&audio)
    );
}

#[test]
fn moving_the_song_ends_what_a_drop_left() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.kicks("a", 120.0, 120.0, 0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 2.0);
    press(&mut rig, true, None);
    run(&mut rig, 3.0);
    press(&mut rig, false, None);
    run(&mut rig, 3.0);
    assert!(rig.state().landing.is_some());
    rig.act(Action::Seek { deck: 0, at: 5.0 });
    run(&mut rig, 0.1);
    assert!(rig.state().landing.is_none());
}

#[test]
fn a_weave_is_one_song_made_of_four() {
    let folder = Folder::new();
    // One is at half the tempo, one has to move by two semitones, and one is so slow that it only
    // lends its drums.
    let mut rig = four(&folder, [120.0, 124.0, 63.0, 98.0], [0, 2, 0, 6]);
    rig.extras.is_muted = true;
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 2.3);
    rig.act(Action::Weave { on: true });
    let (mut audio, mut scenes) = (Vec::new(), Vec::new());
    let mut songs = [false; 4];
    for _ in 0..1200 {
        audio.extend(run(&mut rig, 0.1));
        let state = rig.state();
        let weave = state.weave.expect("it goes on");
        assert!(weave.left <= 32.5);
        if scenes.last() != Some(&weave.parts) {
            scenes.push(weave.parts);
        }
        for side in weave.parts.into_iter().flatten() {
            songs[side] = true;
            assert!(state.decks[side].playing);
        }
        // More than drums would not sound like that song any more.
        assert!(
            weave.parts[0] != Some(3) && weave.parts[2] != Some(3) && weave.parts[3] != Some(3)
        );
    }
    println!("{scenes:?}");
    // Two minutes at 120: a change every 16 seconds, and always another one.
    assert!((7..=9).contains(&scenes.len()), "{}", scenes.len());
    assert!(
        songs.iter().filter(|heard| **heard).count() >= 3,
        "{songs:?}"
    );
    let beats = audio.len() / 24_000;
    for (part, what) in [(0, "basses"), (1, "voices")] {
        let count = doubles(&audio, 0.5, part, &[0, 1, 2, 3]);
        assert!(
            count <= scenes.len(),
            "{count} of {beats} beats with two {what}"
        );
    }
    // Never a hole, and never two or three times as loud.
    let levels: Vec<f64> = audio.chunks(24_000).map(rms).collect();
    let mut sorted = levels.clone();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted[sorted.len() / 2];
    assert!(sorted[0] > usual * 0.25, "{} {usual}", sorted[0]);
    assert!(sorted[sorted.len() - 1] < usual * 1.9);
    // The kicks of all of them fall on the beat of the first one.
    let kicks = clicks_in(&audio);
    assert!(kicks.len() > 100, "{}", kicks.len());
    for at in &kicks[1..] {
        let beats = (at - kicks[0]) / 500.0;
        let off = (beats - beats.round()).abs() * 500.0;
        assert!(off < 8.0, "{off:.1} ms at {at}");
    }
    rig.act(Action::Weave { on: false });
    run(&mut rig, 4.0);
    let state = rig.state();
    assert_eq!(state.decks.iter().filter(|deck| deck.playing).count(), 1);
    assert!(state.weave.is_none());
}

#[test]
fn a_weave_works_without_the_parts() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    for deck in 0..2 {
        let song = folder.kicks(&format!("{deck}"), 120.0 + 3.0 * deck as f64, 150.0, deck);
        song.warm();
        rig.load(deck, song);
    }
    rig.act(Action::Weave { on: true });
    let audio = run(&mut rig, 60.0);
    let state = rig.state();
    assert!(state.weave.is_some());
    assert!(
        longest_silence(&audio) < 1100,
        "{}",
        longest_silence(&audio)
    );
    // Without knowing more, bass and drums come from the same song.
    let parts = state.weave.unwrap().parts;
    assert!(parts[1] == parts[2] && parts[0] == parts[3], "{parts:?}");
}

#[test]
fn looks_come_and_go_without_a_click_and_in_time() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.sine("s", 110.0, 60.0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 1.0);
    let mut before = sharpest(&run(&mut rig, 1.0));
    for name in ["nightcore", "cathedral", "autotune", "phone-call", ""] {
        rig.wear(0, Look::preset(name).map(Box::new));
        let change = sharpest(&run(&mut rig, 0.1));
        run(&mut rig, 1.0);
        // An effect may be rough, but putting it on is not worse than having it.
        let after = sharpest(&run(&mut rig, 1.0));
        let most = before.max(after) * 4.0 + 0.002;
        assert!(change < most, "{name}: {change}, and then {after}");
        before = after;
    }
    let deck = &rig.state().decks[0];
    assert!(deck.look.is_none() && !deck.chain && deck.tempo == 1.0 && deck.lock);

    // One whose effects take 20 ms to answer stays with the other deck.
    let mut rig = both(&folder, 120.0, 124.0, 40.0);
    rig.act(Action::Play { deck: 0 });
    rig.act(Action::Play { deck: 1 });
    run(&mut rig, 1.0);
    let look = Look::own(&[yapdeck_dsp::EffectConfig {
        kind: "distortion".into(),
        enabled: true,
        params: [("drive".to_string(), 0.0)].into(),
    }]);
    assert!(look.lag > 0);
    rig.wear(1, Some(Box::new(look)));
    run(&mut rig, 1.0);
    let off = apart(&run(&mut rig, 8.0));
    assert!(off < 3.0, "{off:.1} ms");
}

#[test]
fn nightcore_is_a_faster_record() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.sine("s", 200.0, 60.0));
    rig.act(Action::Play { deck: 0 });
    rig.wear(0, Look::preset("nightcore").map(Box::new));
    run(&mut rig, 1.0);
    let audio = run(&mut rig, 1.0);
    assert!(tone_in(&audio, 250.0) > 0.2 && tone_in(&audio, 200.0) < 0.02);
    let deck = &rig.state().decks[0];
    assert!((deck.tempo - 1.25).abs() < 1e-3 && !deck.lock && deck.chain);
    assert_eq!(deck.look.as_deref(), Some("nightcore"));
}

#[test]
fn a_finished_mashup_plays_instead_of_the_decks() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    let quiet = 0.3f32;
    let pcm = folder.pcm("mash", 20.0, |n| [((n as f32) * 0.02).sin() * quiet; 2]);
    rig.load(0, folder.kicks("a", 120.0, 60.0, 0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 2.0);
    rig.play_mashup(pcm.clone(), 4.0);
    run(&mut rig, 2.0);
    let state = rig.state();
    assert!(!state.decks[0].playing, "the deck made room");
    let mashup = state.mashup.unwrap();
    assert!(
        mashup.playing && (mashup.at - 6.0).abs() < 0.01,
        "{mashup:?}"
    );
    let audio = run(&mut rig, 1.0);
    assert!((tone_in(&audio, 0.02 * RATE / std::f64::consts::TAU) - 0.3).abs() < 0.01);

    rig.pause_mashup(true);
    run(&mut rig, 0.5);
    let at = rig.state().mashup.unwrap().at;
    assert!((at - 7.0).abs() < 0.01 && !rig.state().mashup.unwrap().playing);
    rig.pause_mashup(false);
    // Going somewhere else in it does not click.
    let still = sharpest(&run(&mut rig, 1.0));
    rig.play_mashup(pcm.clone(), 12.0);
    assert!(sharpest(&run(&mut rig, 1.0)) < still * 6.0 + 0.002);
    assert!((rig.state().mashup.unwrap().at - 13.0).abs() < 0.01);

    // A deck takes over, and after that it can go on or be let go of.
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 0.2);
    let state = rig.state();
    assert!(state.decks[0].playing && !state.mashup.unwrap().playing);
    rig.stop_mashup();
    run(&mut rig, 0.1);
    assert!(rig.state().mashup.is_none());
    rig.waste().for_each(drop);
    assert_eq!(Arc::strong_count(&pcm), 1, "its file can be deleted");
}

#[test]
fn a_song_that_is_taken_off_is_closed() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    let song = folder.kicks("a", 120.0, 30.0, 0);
    rig.load(0, song.clone());
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 1.0);
    rig.unload(0);
    run(&mut rig, 0.2);
    rig.waste().for_each(drop);
    assert_eq!(Arc::strong_count(&song), 1);
    assert!(rig.state().decks[0].track.is_none());
}

#[test]
fn a_thrown_record_spins_out_and_finds_the_beat_again() {
    let folder = Folder::new();
    let mut rig = both(&folder, 120.0, 120.0, 60.0);
    rig.act(Action::Play { deck: 0 });
    rig.act(Action::Play { deck: 1 });
    run(&mut rig, 3.0);
    for (slip, speed) in [
        (false, Some(-6.0)),
        (false, None),
        (true, Some(5.0)),
        (true, None),
    ] {
        rig.act(Action::Touch { deck: 1 });
        for _ in 0..20 {
            // Many small movements within a block.
            for _ in 0..5 {
                rig.act(Action::Drag { deck: 1, by: 0.003 });
            }
            run(&mut rig, 0.008);
        }
        rig.act(Action::LetGo {
            deck: 1,
            slip,
            speed,
        });
        run(&mut rig, 0.05);
        if speed.is_some() {
            assert!(
                (rig.state().decks[1].speed - 1.0).abs() > 1.0,
                "it still spins"
            );
        }
        run(&mut rig, 1.5);
        assert!((rig.state().decks[1].speed - 1.0).abs() < 0.05);
        let off = apart(&run(&mut rig, 4.0));
        assert!(off < 3.0, "{slip} {speed:?}: {off:.1} ms");
    }
}

#[test]
fn making_sound_never_asks_the_system_for_anything() {
    let folder = Folder::new();
    let mut rig = four(&folder, [120.0, 124.0, 118.0, 122.0], [0; 4]);
    let mut state: State = rig.state();
    for deck in 0..4 {
        rig.act(Action::Play { deck });
    }
    let mix = |style, to| Action::Mix {
        style: Some(style),
        beats: None,
        to: Some(to),
    };
    let steps: Vec<(&str, f64, Vec<Action>)> = vec![
        ("four decks", 2.0, vec![]),
        ("jump", 0.5, vec![Action::Seek { deck: 1, at: 60.0 }]),
        (
            "loop",
            2.0,
            vec![Action::Loop {
                deck: 1,
                beats: Some(1.0),
            }],
        ),
        (
            "roll",
            1.0,
            vec![Action::Roll {
                deck: 2,
                beats: Some(0.25),
            }],
        ),
        (
            "roll over",
            1.0,
            vec![Action::Roll {
                deck: 2,
                beats: None,
            }],
        ),
        (
            "hand",
            1.0,
            vec![Action::Touch { deck: 3 }, Action::Drag { deck: 3, by: 0.8 }],
        ),
        (
            "throw",
            1.0,
            vec![Action::LetGo {
                deck: 3,
                slip: false,
                speed: Some(20.0),
            }],
        ),
        (
            "epic",
            30.0,
            vec![Action::Pause { deck: 1 }, mix(Style::Epic, 1)],
        ),
        ("double", 30.0, vec![mix(Style::DoubleDrop, 2)]),
        (
            "drop",
            4.0,
            vec![Action::Drop {
                down: true,
                kind: Some(DropKind::Vocal),
            }],
        ),
        (
            "high",
            20.0,
            vec![Action::Drop {
                down: false,
                kind: None,
            }],
        ),
        ("weave", 60.0, vec![Action::Weave { on: true }]),
        ("no weave", 4.0, vec![Action::Weave { on: false }]),
        ("alone", 5.0, vec![Action::Auto { on: true }]),
    ];
    for (name, seconds, actions) in steps {
        for action in actions {
            rig.act(action);
        }
        ASKED.set(0);
        run(&mut rig, seconds);
        assert_eq!(ASKED.get(), 0, "{name}");
        state = rig.state();
        rig.waste().for_each(drop);
    }
    drop(state);
}
