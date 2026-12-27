//! Mixes made without a sound card. The left ear hears one song and the right ear the other, so
//! that what they do can be told apart.

use crate::{rig::Rig, Action, Effect, Frame, Grid, Key, Section, Track, BLOCK, EFFECTS, STYLES};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU32, Ordering::Relaxed},
        Arc,
    },
};
use yapdeck_studio::{Pcm, Store};

const RATE: f64 = 48_000.0;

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
        rig.render(&mut main, &mut ears);
        all.extend_from_slice(&main);
    }
    assert!(all
        .iter()
        .flatten()
        .all(|x| x.is_finite() && x.abs() <= 1.0));
    all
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
    });
    run(&mut rig, 0.1);
    let at = rig.state().decks[0].at;
    assert!((at - 6.2).abs() < 0.08, "{at}");
}

#[test]
fn every_way_into_the_next_song_works() {
    for style in STYLES {
        let folder = Folder::new();
        let mut rig = both(&folder, 124.0, 120.0, 80.0);
        rig.act(Action::Fader { value: 0.0 });
        rig.act(Action::Play { deck: 0 });
        run(&mut rig, 6.0);
        rig.act(Action::Mix {
            style: Some(style),
            beats: None,
        });
        let mut audio = Vec::new();
        for _ in 0..30 {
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
        // Never a hole of more than a bar.
        let longest = audio
            .chunks(2400)
            .map(|part| {
                part.iter()
                    .flatten()
                    .fold(0.0f32, |peak, x| peak.max(x.abs()))
            })
            .fold((0, 0), |(longest, now), peak| {
                let now = if peak < 0.01 { now + 1 } else { 0 };
                (longest.max(now), now)
            });
        assert!(
            longest.0 < 40,
            "{style:?}: silent for {} ms",
            longest.0 * 50
        );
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

#[test]
fn the_drop_lands_on_a_strong_part() {
    let folder = Folder::new();
    let mut rig = Rig::new();
    rig.load(0, folder.kicks("a", 120.0, 70.0, 0));
    rig.act(Action::Play { deck: 0 });
    run(&mut rig, 5.0);
    rig.act(Action::Drop { down: true });
    run(&mut rig, 6.0);
    assert!(rig.state().tension.unwrap() > 0.8);
    rig.act(Action::Drop { down: false });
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

/// Prints how much of a core both decks need at their worst.
#[test]
fn it_is_quick_enough() {
    let folder = Folder::new();
    let mut rig = both(&folder, 120.0, 126.0, 40.0);
    rig.act(Action::Tempo {
        deck: 0,
        value: 1.03,
    });
    for deck in [0, 1] {
        rig.act(Action::Play { deck });
        for effect in EFFECTS {
            rig.act(Action::Effect {
                deck,
                effect,
                on: Some(true),
                amount: Some(0.5),
            });
        }
    }
    let begin = std::time::Instant::now();
    run(&mut rig, 10.0);
    let share = begin.elapsed().as_secs_f64() / 10.0;
    println!(
        "both decks with every effect: {:.1} % of a core",
        share * 100.0
    );
    assert!(share < 0.6);
}
