use crate::*;
use std::{f32::consts::TAU, fs, path::PathBuf};
use yapdeck_beat::{Key, Song};
use yapdeck_studio::Store;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("yapdeck-mashup-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn store(&self) -> Store {
        Store::new(self.0.clone()).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Semitones above the tonic of the chords, one for each bar.
const CHORDS: [[i32; 3]; 4] = [[0, 4, 7], [7, 11, 14], [9, 12, 16], [5, 9, 12]];
const BARS: usize = 48;
const FIRST: f64 = 0.31;

/// A song with known beats: 8 bars without a voice, then two bars sung and half a bar of rest.
/// The loudest part is in the middle.
fn song(store: &Store, name: &str, bpm: f64, tonic: i32, sings: bool, split: bool) -> Source {
    let beat = 60.0 / bpm;
    let seconds = FIRST + BARS as f64 * 4.0 * beat + 0.5;
    let count = (seconds * 48_000.0) as usize;
    let hertz = |semitones: i32| 261.63 * 2f32.powf((tonic + semitones) as f32 / 12.0);
    let mut parts = vec![vec![[0.0f32; 2]; count]; 4];
    let mut seed = 1u32;
    for n in 0..count {
        let time = n as f64 / 48_000.0 - FIRST;
        let at = time / beat;
        if !(0.0..BARS as f64 * 4.0).contains(&at) {
            continue;
        }
        let bar = (at / 4.0) as usize;
        let chord = CHORDS[bar % 4];
        let t = time as f32;
        let wave = |hertz: f32| (t * hertz * TAU).sin();
        let since = ((at - at.floor()) * beat) as f32;
        let big = if (24..40).contains(&bar) { 1.0 } else { 0.6 };

        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let kick = (TAU * (50.0 * since + 3.0 * (1.0 - (-since / 0.02).exp()))).sin()
            * (-since / 0.09).exp();
        let snare = if at as usize % 2 == 1 {
            noise * (-since / 0.05).exp()
        } else {
            0.0
        };
        parts[1][n] = [(kick * 0.6 + snare * 0.3) * big; 2];

        let hold = ((at % 4.0) as f32 * 8.0)
            .min((4.0 - at % 4.0) as f32 * 8.0)
            .min(1.0);
        parts[2][n] = [wave(hertz(chord[0]) / 4.0) * 0.25 * big * hold; 2];
        let pad: f32 = chord
            .iter()
            .map(|note| wave(hertz(*note)) + 0.3 * wave(hertz(*note) * 2.0))
            .sum();
        parts[3][n] = [pad * 0.06 * big * hold; 2];

        let place = at % 8.0;
        if sings && bar >= 8 && place < 7.0 {
            let note = chord[(at * 2.0) as usize % 3];
            let hold = (place as f32 * 8.0)
                .min((7.0 - place) as f32 * 8.0)
                .min(1.0);
            let voice: f32 = (1..6)
                .map(|k| wave(hertz(note) * k as f32) / k as f32)
                .sum();
            parts[0][n] = [voice * 0.24 * hold * big; 2];
        }
    }
    let whole: Vec<Frame> = (0..count)
        .map(|n| [0, 1].map(|side| parts.iter().map(|part| part[n][side]).sum()))
        .collect();
    let save = |part: &str, sound: &[Frame]| {
        store
            .write(&format!("{name}-{part}"), |writer| writer.push(sound))
            .unwrap()
    };
    let pcm = save("song", &whole);
    let stems = split.then(|| [0, 1, 2, 3].map(|n| save(&n.to_string(), &parts[n])));
    let song = Song {
        duration: seconds,
        bpm: bpm as f32,
        beats: (0..=BARS * 4)
            .map(|n| (FIRST + n as f64 * beat) as f32)
            .collect(),
        sure: 1.0,
        key: Some(Key {
            tonic: tonic.rem_euclid(12) as u8,
            minor: false,
        }),
        key_sure: 1.0,
        end: seconds,
        ..Song::default()
    };
    Source::new(name.into(), name.into(), song, pcm, stems)
}

fn wish(seed: u64) -> Wish {
    Wish {
        seed,
        seconds: Some(100.0),
        ..Wish::default()
    }
}

fn power(pcm: &yapdeck_studio::Pcm, from: f64, to: f64) -> f32 {
    let from = (from.max(0.0) * 48_000.0) as i64;
    let mut audio = vec![[0.0; 2]; ((to * 48_000.0) as i64 - from).max(1) as usize];
    pcm.read(from, &mut audio);
    audio.iter().flatten().map(|x| x * x).sum::<f32>() / audio.len() as f32
}

/// When each singer has the word, in seconds, from the gates of the plan.
fn words(plan: &Plan) -> Vec<(usize, f64, f64)> {
    let mut words = Vec::new();
    for lane in plan.lanes.iter().filter(|lane| lane.stem == Stem::Voice) {
        let mut open = None;
        for (at, level) in &lane.gain {
            match (open, *level > -50.0) {
                (None, true) => open = Some(*at),
                (Some(from), false) => {
                    words.push((lane.song, from * plan.beat(), at * plan.beat()));
                    open = None;
                }
                _ => {}
            }
        }
    }
    words.sort_by(|a, b| a.1.total_cmp(&b.1));
    words
}

#[test]
fn two_songs_become_one() {
    let folder = Folder::new("two");
    let store = folder.store();
    let sources = [
        song(&store, "a", 120.0, 0, true, true),
        song(&store, "b", 126.0, 2, true, true),
    ];
    let plan = plan(&sources, &wish(1), |_| true).unwrap();
    // Two semitones apart, and one of them has to move.
    let apart = plan.songs[1].pitch - plan.songs[0].pitch;
    assert!(
        [-2.0, 5.0, -7.0, 3.0].contains(&apart.round()) || plan.verdict > 0.4,
        "{apart}"
    );
    assert!(plan
        .sections
        .iter()
        .any(|section| section.kind == Kind::Drop));
    for section in &plan.sections {
        let bars = (section.to - section.from) / plan.beat() / 4.0;
        assert!(
            (bars - bars.round()).abs() < 1e-6 && bars.round() as usize % 4 == 0,
            "{section:?}"
        );
    }

    let mut last = -1.0;
    let rendered = render(&sources, &plan, &store, "mix", |done| {
        assert!(done >= last && done <= 1.0);
        last = done;
        true
    })
    .unwrap();
    assert!(rendered.peak <= -1.0, "{} dBTP", rendered.peak);
    assert!(
        (rendered.loudness + 14.0).abs() < 1.5,
        "{} LUFS",
        rendered.loudness
    );
    assert!((rendered.mix.duration() - plan.duration).abs() < 0.01);

    // Every kick is on the beat, whichever song it comes from.
    for track in &rendered.tracks {
        let Some(lane) = track
            .lane
            .map(|n| &plan.lanes[n])
            .filter(|lane| lane.stem == Stem::Drums)
        else {
            continue;
        };
        for clip in &lane.clips {
            for beat in clip.at.ceil() as usize + 9..(clip.at + clip.beats) as usize - 5 {
                let time = beat as f64 * plan.beat();
                let (before, after) = (
                    power(&track.pcm, time - 0.012, time - 0.003),
                    power(&track.pcm, time + 0.004, time + 0.013),
                );
                assert!(
                    after > before * 6.0 || after < 1e-6,
                    "beat {beat} of song {}: {before} {after}",
                    lane.song
                );
            }
        }
    }
    // The tracks together are the mix, before the limiter.
    let section = &plan.sections[1];
    let sum: f32 = rendered
        .tracks
        .iter()
        .map(|track| power(&track.pcm, section.from, section.to))
        .sum();
    let gain = rendered.gain * 10f32.powf(rendered.moves[1] / 20.0);
    let is = power(&rendered.mix, section.from, section.to) / (gain * gain);
    assert!((0.5..1.6).contains(&(is / sum)), "{}", is / sum);

    let parts = ["voice", "drums", "bass", "rest", "song", "effects"];
    let project = project(
        &plan,
        &rendered,
        &Words {
            parts,
            kind: &|kind| format!("{kind:?}"),
        },
    );
    assert_eq!(project.tracks.len(), rendered.tracks.len());
    assert!((project.length() - plan.duration).abs() < 0.1);
    for track in &project.tracks {
        assert!(track
            .clips
            .windows(2)
            .all(|pair| pair[0].end() <= pair[1].start + 1e-6));
    }
}

#[test]
fn versions_differ_and_keep_the_rules() {
    let folder = Folder::new("versions");
    let store = folder.store();
    let sources = [
        song(&store, "a", 100.0, 0, true, true),
        song(&store, "b", 112.0, 5, true, true),
    ];
    let mut drops = std::collections::HashSet::new();
    let mut avoid = Vec::new();
    for seed in 0..24 {
        let wish = Wish {
            chaos: seed as f32 % 5.0 / 4.0,
            first_voice: (seed % 3 == 0).then_some(seed as usize / 3 % 2),
            avoid: if seed % 4 == 0 {
                avoid.clone()
            } else {
                Vec::new()
            },
            ..wish(seed)
        };
        let made = plan(&sources, &wish, |_| true).unwrap();
        assert_eq!(made, plan(&sources, &wish, |_| true).unwrap());
        let first = made.sections.iter().find_map(|section| section.voice);
        if let Some(wanted) = wish.first_voice {
            assert_eq!(first, Some(wanted));
        }
        drops.insert(format!("{:?}", made.drops));
        avoid.push(seed);

        let words = words(&made);
        assert!(words.len() > 6);
        for pair in words.windows(2) {
            assert!(
                pair[0].0 == pair[1].0 || pair[0].2 <= pair[1].1 + 0.02,
                "two voices: {pair:?}"
            );
        }
        // Two bars of singing, less one beat, are never cut short.
        for (song, from, to) in &words {
            let beats = (to - from) / made.beat()
                * if made.songs[*song].times == 2.0 {
                    0.5
                } else {
                    1.0
                };
            assert!(beats > 6.8, "{beats} beats of song {song} at {from}");
        }
        for one in made
            .lanes
            .iter()
            .filter(|lane| lane.stem == Stem::Bass && lane.song == 0)
        {
            for two in made
                .lanes
                .iter()
                .filter(|lane| lane.stem == Stem::Bass && lane.song == 1)
            {
                for (a, b) in one
                    .clips
                    .iter()
                    .flat_map(|a| two.clips.iter().map(move |b| (a, b)))
                {
                    let both = (a.at + a.beats).min(b.at + b.beats) - a.at.max(b.at);
                    assert!(both < 0.05, "two basses for {both} beats");
                }
            }
        }
    }
    assert!(drops.len() > 8, "{} different ones", drops.len());
}

#[test]
fn songs_that_were_not_split_take_turns() {
    let folder = Folder::new("whole");
    let store = folder.store();
    let sources = [
        song(&store, "a", 120.0, 0, true, false),
        song(&store, "b", 124.0, 0, true, false),
    ];
    let plan = plan(&sources, &wish(3), |_| true).unwrap();
    assert!(plan.warnings.contains(&Warning::NoParts));
    let rendered = render(&sources, &plan, &store, "mix", |_| true).unwrap();
    assert!(rendered.peak <= -1.0 && rendered.loudness > -17.0);
}

#[test]
fn nobody_has_to_sing_and_anybody_can_stop_it() {
    let folder = Folder::new("mute");
    let store = folder.store();
    let sources = [
        song(&store, "a", 128.0, 0, false, true),
        song(&store, "b", 86.0, 9, false, true),
    ];
    let plan = plan(&sources, &wish(5), |_| true).unwrap();
    assert!(plan.reasons.contains(&Reason::NobodySings));
    assert!(plan.lanes.iter().any(|lane| lane.lead));
    let mut asked = 0;
    let stopped = render(&sources, &plan, &store, "mix", |_| {
        asked += 1;
        asked < 4
    });
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert!(store.get("mix").is_none());
}
