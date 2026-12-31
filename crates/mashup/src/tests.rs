use crate::{lanes::words, *};
use std::{
    f32::consts::TAU,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc, Mutex, PoisonError, Weak,
    },
    time::Instant,
};
use yapdeck_beat::{Key, Song};
use yapdeck_studio::Store;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        // One may still be going away while the next one with this name is made.
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Relaxed);
        let name = format!("yapdeck-mashup-{name}-{}-{count}", std::process::id());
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
const BARS: usize = 40;
const FIRST: f64 = 0.31;

/// A song with known beats: 8 bars without a voice, then two bars sung and half a bar of rest.
/// The loudest part is in the middle.
fn song(store: &Store, name: &str, bpm: f64, tonic: i32, sings: bool, split: bool) -> Source {
    made_of(store, name, bpm, tonic, [sings, true, true, true], split)
}

/// The same with only some of its parts. Of the others there is as little left as when a real song
/// is taken apart.
fn made_of(store: &Store, name: &str, bpm: f64, tonic: i32, has: [bool; 4], split: bool) -> Source {
    sung_in(store, name, bpm, tonic, has, split, 8.0)
}

/// The same with sentences of so many beats, the last one of which is silent. Those that are longer
/// than two bars have a short breath in every other bar, which is not the end of anything.
fn sung_in(
    store: &Store,
    name: &str,
    bpm: f64,
    tonic: i32,
    has: [bool; 4],
    split: bool,
    sentence: f64,
) -> Source {
    let sings = has[0];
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
        let big = if (20..32).contains(&bar) { 1.0 } else { 0.6 };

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

        let place = at % sentence;
        let is_breath = place > 4.0 && (place % 8.0) * beat < 0.07;
        if sings && bar >= 8 && place < sentence - 1.0 && !is_breath {
            let note = chord[(at * 2.0) as usize % 3];
            let hold = (place as f32 * 8.0)
                .min((sentence - 1.0 - place) as f32 * 8.0)
                .min(1.0);
            let voice: f32 = (1..6)
                .map(|k| wave(hertz(note) * k as f32) / k as f32)
                .sum();
            parts[0][n] = [voice * 0.24 * hold * big; 2];
        }
    }
    for (part, _) in parts.iter_mut().zip(has).filter(|(_, has)| !has) {
        for frame in part.iter_mut() {
            *frame = frame.map(|x| x * 0.004);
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

fn power(pcm: &yapdeck_studio::Pcm, from: f64, to: f64) -> f32 {
    let from = (from.max(0.0) * 48_000.0) as i64;
    let mut audio = vec![[0.0; 2]; ((to * 48_000.0) as i64 - from).max(1) as usize];
    pcm.read(from, &mut audio);
    audio.iter().flatten().map(|x| x * x).sum::<f32>() / audio.len() as f32
}

/// The rules that no wish can break.
fn check(plan: &Plan, what: &str) {
    let pulse = plan.pulse();
    for section in &plan.sections {
        let bars = (pulse.beat(section.to) - pulse.beat(section.from)) / 4.0;
        assert!(
            (bars - bars.round()).abs() < 1e-6 && bars.round() as usize % 4 == 0,
            "{what}: {section:?}"
        );
    }
    let sounds = |lane: &&Lane| lane.stem == Stem::Voice;
    // Only one leads at a time, and is never cut short: two bars of singing, less one beat.
    let mut leads: Vec<(f64, f64, usize)> = Vec::new();
    let end = plan
        .sections
        .last()
        .map_or(0.0, |last| pulse.beat(last.from));
    let is_end = |beat: f64| beat > end - 2.0;
    for lane in plan.lanes.iter().filter(sounds).filter(|lane| lane.lead) {
        for (from, to) in words(lane) {
            let beats = (to - from) / f64::from(lane.times);
            // Those in the last bars may have begun before them.
            assert!(
                beats > 6.8 || from < 0.1 || is_end(from),
                "{what}: {beats} beats of song {} at {from}, {} higher: {:?}",
                lane.song,
                lane.tune,
                lane.gain
                    .iter()
                    .filter(|point| (point.0 - from).abs() < 20.0)
                    .collect::<Vec<_>>()
            );
            leads.push((from, to, lane.song));
        }
    }
    leads.sort_by(|a, b| a.0.total_cmp(&b.0));
    for pair in leads.windows(2) {
        assert!(
            pair[0].1 <= pair[1].0 + 0.05,
            "{what}: two voices: {pair:?}"
        );
    }
    // Whoever answers waits for a pause, unless they sing along.
    let guests = plan.lanes.iter().filter(sounds);
    for lane in guests.filter(|lane| lane.guest && lane.tune == 0.0) {
        for clip in &lane.clips {
            let end = clip.at + clip.beats;
            let clash = leads
                .iter()
                .find(|word| word.0 + 0.15 < end && word.1 - 0.15 > clip.at);
            assert!(clash.is_none(), "{what}: {clip:?} over {clash:?}");
        }
    }
    // One bass at a time.
    let basses: Vec<(usize, &Clip)> = plan
        .lanes
        .iter()
        .enumerate()
        .filter(|(_, lane)| lane.stem == Stem::Bass)
        .flat_map(|(n, lane)| lane.clips.iter().map(move |clip| (n, clip)))
        .collect();
    for (n, a) in &basses {
        for (m, b) in &basses {
            let both = (a.at + a.beats).min(b.at + b.beats) - a.at.max(b.at);
            assert!(n == m || both < 0.06, "{what}: two basses for {both} beats");
        }
    }
    for song in &plan.used {
        let speed = plan.songs[*song].speed;
        assert!(
            (0.83..1.21).contains(&speed),
            "{what}: {speed} times as fast"
        );
    }
    assert!((0.0..=1.0).contains(&plan.verdict));
    for lane in &plan.lanes {
        for curve in [&lane.gain, &lane.low_cut, &lane.high_cut] {
            let is_even = curve.windows(2).all(|pair| pair[0].0 <= pair[1].0 + 0.05);
            assert!(
                is_even,
                "{what}: {:?} {:?}",
                lane.stem,
                &curve[..curve.len().min(12)]
            );
        }
        let sorted = lane.clips.windows(2).all(|pair| pair[0].at <= pair[1].at);
        assert!(sorted, "{what}: {:?}", lane.clips);
    }
}

#[test]
fn two_songs_become_one() {
    let folder = Folder::new("two");
    let store = folder.store();
    let sources = [
        song(&store, "a", 120.0, 0, true, true),
        song(&store, "b", 126.0, 2, true, true),
    ];
    let wish = Wish {
        seconds: Some(100.0),
        ..Wish::default()
    };
    let plan = plan(&sources, &wish, |_| true).unwrap();
    check(&plan, "two");
    let pulse = plan.pulse();
    let mut last = -1.0;
    let rendered = render(&sources, &plan, &store, "mix", |done| {
        assert!(done >= last && done <= 1.0, "{last} {done}");
        last = done;
        true
    })
    .unwrap();
    assert!(rendered.peak <= -1.9, "{} dBTP", rendered.peak);
    assert!(
        (-14.5..-8.5).contains(&rendered.loudness),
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
        for clip in lane.clips.iter().filter(|clip| clip.beats > 20.0) {
            for beat in clip.at.ceil() as usize + 9..(clip.at + clip.beats) as usize - 5 {
                let time = pulse.time(beat as f64);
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
    // Each drop is louder than what leads to it.
    let level = |section: &Section| {
        let long = (section.to - section.from).min(8.0);
        10.0 * power(&rendered.mix, section.from, section.from + long).log10()
    };
    for pair in plan.sections.windows(2) {
        if pair[1].kind == Kind::Drop {
            let (before, after) = (level(&pair[0]), level(&pair[1]));
            assert!(after > before + 1.0, "{before} {after} {pair:?}");
        }
    }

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

    // Whoever changes their mind does not have to wait.
    let mut stopped = None;
    let result = render(&sources, &plan, &store, "other", |done| {
        if done > 0.1 && stopped.is_none() {
            stopped = Some(Instant::now());
        }
        stopped.is_none()
    });
    assert!(matches!(result, Err(Error::Cancelled)));
    let waited = stopped.unwrap().elapsed().as_secs_f32();
    assert!(waited < 1.5, "{waited} s");
    assert!(store.get("other").is_none());
}

/// Four songs that go together, the last one without a singer. It takes a while to make them, so
/// all tests that run at the same time have the same ones.
struct Friends {
    songs: Vec<Source>,
    _folder: Folder,
}

fn friends() -> Arc<Friends> {
    static SHARED: Mutex<Weak<Friends>> = Mutex::new(Weak::new());
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(friends) = shared.upgrade() {
        return friends;
    }
    let folder = Folder::new("friends");
    let store = folder.store();
    let songs = [
        ("a", 100.0, 0),
        ("b", 108.0, 5),
        ("c", 104.0, 7),
        ("d", 96.0, 2),
    ]
    .map(|(name, bpm, tonic)| song(&store, name, bpm, tonic, name != "d", true));
    for song in &songs {
        assert!(song.study(&|_| true).is_some());
    }
    let friends = Arc::new(Friends {
        songs: songs.into(),
        _folder: folder,
    });
    *shared = Arc::downgrade(&friends);
    friends
}

#[test]
fn every_preset_keeps_the_rules() {
    let friends = friends();
    let sources = &friends.songs;
    let mut seen = std::collections::HashSet::new();
    for preset in Preset::ALL {
        for count in 2..=4 {
            let wish = Wish {
                preset,
                seed: count as u64,
                ..Wish::default()
            };
            let what = format!("{preset:?} of {count}");
            let made = plan(&sources[..count], &wish, |_| true).unwrap();
            check(&made, &what);
            if preset != Preset::Vocal && preset != Preset::Short {
                assert_eq!(made.used.len(), count, "{what}");
            }
            let long = wish.length(count);
            assert!(
                (long * 0.6..long * 1.5).contains(&made.duration),
                "{what}: {} instead of {long}",
                made.duration
            );
            let kinds: Vec<Kind> = made.sections.iter().map(|section| section.kind).collect();
            if count == 2 {
                seen.insert(format!("{kinds:?}"));
            }
            let drops = kinds.contains(&Kind::Drop);
            assert_eq!(drops, preset != Preset::Chill, "{what}: {kinds:?}");
        }
    }
    assert!(seen.len() >= 7, "{seen:?}");
}

#[test]
fn whoever_was_wished_for_sings_and_plays() {
    let friends = friends();
    let two = &friends.songs[..2];
    for voices in [Voices::One, Voices::Turns, Voices::Together, Voices::None] {
        for (lead, beat) in [(None, None), (Some(1), Some(0)), (Some(0), Some(0))] {
            let wish = Wish {
                voices: Some(voices),
                lead,
                beat,
                chaos: Some(0.9),
                ..Wish::default()
            };
            let what = format!("{voices:?} {lead:?} {beat:?}");
            let made = plan(two, &wish, |_| true).unwrap();
            check(&made, &what);
            let singers = || made.sections.iter().flat_map(|section| &section.voices);
            if voices == Voices::None {
                assert_eq!(singers().count(), 0, "{what}");
                continue;
            }
            assert!(
                lead.is_none() || singers().next().copied() == lead,
                "{what}"
            );
            let mut all: Vec<_> = singers().collect();
            all.sort();
            all.dedup();
            assert_eq!(
                all.len(),
                if voices == Voices::One { 1 } else { 2 },
                "{what}"
            );
            if beat.is_some() {
                let drums = made.sections.iter().filter_map(|section| section.drums);
                assert!(drums.into_iter().all(|song| Some(song) == beat), "{what}");
            }
        }
    }
}

#[test]
fn small_wishes_are_heard_too() {
    let friends = friends();
    let two = &friends.songs[..2];
    let muted = Wish {
        muted: vec![0],
        ..Wish::default()
    };
    let made = plan(two, &muted, |_| true).unwrap();
    assert!(made
        .sections
        .iter()
        .all(|section| !section.voices.contains(&0)));
    for kind in DropKind::ALL {
        let wish = Wish {
            drop_kind: Some(kind),
            drops: Some(2),
            effects: Some(1.0),
            ..Wish::default()
        };
        check(&plan(two, &wish, |_| true).unwrap(), &format!("{kind:?}"));
    }
}

#[test]
fn another_seed_is_another_mashup() {
    let friends = friends();
    let two = &friends.songs[..2];
    let mut drops = std::collections::HashSet::new();
    let mut avoid = Vec::new();
    for seed in 0..8 {
        let wish = Wish {
            seed,
            avoid: avoid.clone(),
            ..Wish::default()
        };
        let made = plan(two, &wish, |_| true).unwrap();
        check(&made, &format!("seed {seed}"));
        assert_eq!(made, plan(two, &wish, |_| true).unwrap());
        drops.insert(format!("{:?}", made.drops));
        avoid.push(seed);
    }
    assert!(drops.len() > 5, "{} different ones", drops.len());
}

/// The way it was meant: both songs all the time, and never the same pair for long.
#[test]
fn songs_are_woven_into_each_other() {
    let folder = Folder::new("woven");
    let store = folder.store();
    // As far apart as they can be, and close.
    for (n, bpm) in [97.0, 124.0].into_iter().enumerate() {
        let sources = [
            song(&store, &format!("a{n}"), 129.0, 0, true, true),
            song(&store, &format!("b{n}"), bpm, 7, true, true),
        ];
        for (preset, weave) in [
            (Preset::Auto, None),
            (Preset::Party, None),
            (Preset::Duel, None),
            (Preset::Chill, Some(Weave::Always)),
            (Preset::Auto, Some(Weave::Often)),
        ] {
            let wish = Wish {
                preset,
                weave,
                seconds: Some(130.0),
                ..Wish::default()
            };
            let what = format!("{bpm} {preset:?} {weave:?}");
            let made = plan(&sources, &wish, |_| true).unwrap();
            check(&made, &what);
            // It may breathe a little, but never so much that anybody stumbles.
            let bpms = || made.tempo.iter().map(|step| step.1);
            let (least, most) = (bpms().fold(f64::MAX, f64::min), bpms().fold(0.0, f64::max));
            assert!(most < least * 1.1, "{what}: {:?}", made.tempo);
            assert!(
                made.tempo
                    .windows(2)
                    .all(|x| (x[1].1 / x[0].1).ln().abs() < 0.03),
                "{what}: {:?}",
                made.tempo
            );
            let pulse = made.pulse();
            let turns: Vec<&Turn> = made.sections.iter().flat_map(|part| &part.turns).collect();
            let mut alone = 0.0;
            let edges = [&made.sections[0], &made.sections[made.sections.len() - 1]];
            for turn in &turns {
                let songs = [turn.voice, turn.drums, turn.bass, turn.music];
                let is_there = |song: usize| songs.contains(&Some(song));
                // How a song begins and ends is heard as it is.
                let is_edge = edges
                    .iter()
                    .any(|part| turn.from >= part.from && turn.to <= part.to);
                if !(is_edge || is_there(0) && is_there(1)) {
                    alone += turn.to - turn.from;
                }
                let bars = (pulse.beat(turn.to) - pulse.beat(turn.from)) / 4.0;
                assert!(bars < 16.1, "{what}: {bars} bars of {turn:?}");
            }
            assert!(alone < 0.12 * made.duration, "{what}: {alone} s: {turns:?}");
            // Each of them has its say.
            for song in [0, 1] {
                let sings = turns.iter().filter(|turn| turn.voice == Some(song));
                let sung: f64 = sings.map(|turn| turn.to - turn.from).sum();
                assert!(sung > 15.0, "{what}: {song} sings for {sung} s");
            }
        }
    }
    // The old way is still there for whoever wants it.
    let sources = [
        song(&store, "a", 129.0, 0, true, true),
        song(&store, "b", 126.0, 7, true, true),
    ];
    let wish = Wish {
        weave: Some(Weave::Parts),
        ..Wish::default()
    };
    check(&plan(&sources, &wish, |_| true).unwrap(), "parts");
}

/// Beats of the stretches in which only one song is heard for long, by what is known about its
/// parts and not by what the plan says.
fn alone(sources: &[Source], wish: &Wish, plan: &Plan) -> Vec<(f64, f64)> {
    let details = sources
        .iter()
        .map(|x| x.study(&|_| true).unwrap())
        .collect();
    let taste = wish.taste(sources.len());
    let mut stage = cast::Stage::new(sources, details, &taste);
    for lane in &plan.lanes {
        stage.player(lane.song, lane.times);
    }
    ear::listen(&stage, plan, true).lonely
}

#[test]
fn no_song_is_ever_alone_for_long() {
    let folder = Folder::new("alone");
    let store = folder.store();
    let all = [true; 4];
    // As far apart as two songs can be, one without drums and a bass, one that has only chords, and
    // one of which there is nothing but a voice.
    let others = [
        ("far", 85.0, all),
        ("piano", 112.0, [true, false, false, true]),
        ("pad", 126.0, [false, false, false, true]),
        ("voice", 118.0, [true, false, false, false]),
    ];
    let presets = [
        (Preset::Auto, None),
        (Preset::Vocal, None),
        (Preset::Festival, None),
        (Preset::Auto, Some(Weave::Parts)),
    ];
    let first = |name: &str| song(&store, name, 120.0, 0, true, true);
    for (name, bpm, has) in others {
        let other = made_of(&store, name, bpm, 5, has, true);
        let sources = [first(&format!("first-{name}")), other];
        for (preset, weave) in presets {
            let wish = Wish {
                preset,
                weave,
                ..Wish::default()
            };
            let what = format!("{name} {preset:?} {weave:?}");
            let made = plan(&sources, &wish, |_| true).unwrap();
            check(&made, &what);
            assert_eq!(made.used, [0, 1], "{what}");
            let alone = alone(&sources, &wish, &made);
            assert!(alone.is_empty(), "{what}: {alone:?} {:?}", made.sections);
            // Over the whole length, not only at the ends.
            let end = made.pulse().beat(made.duration);
            for song in [0, 1] {
                for third in 0..3 {
                    let from = end * f64::from(third) / 3.0;
                    let is_there =
                        |clip: &Clip| clip.at < from + end / 3.0 && clip.at + clip.beats > from;
                    let mut lanes = made.lanes.iter().filter(|lane| lane.song == song);
                    assert!(
                        lanes.any(|lane| lane.clips.iter().any(is_there)),
                        "{what}: {song} is missing from {from}"
                    );
                }
            }
        }
    }
}

#[test]
fn four_songs_that_have_nothing_in_common_are_all_heard() {
    let folder = Folder::new("four");
    let store = folder.store();
    let sources = [
        song(&store, "a", 128.0, 0, true, true),
        song(&store, "b", 92.0, 6, true, true),
        made_of(&store, "c", 110.0, 3, [false, false, false, true], true),
        made_of(&store, "d", 75.0, 8, [true, true, false, true], true),
    ];
    for preset in [Preset::Auto, Preset::Party] {
        let wish = Wish {
            preset,
            ..Wish::default()
        };
        let made = plan(&sources, &wish, |_| true).unwrap();
        check(&made, &format!("{preset:?}"));
        assert!(made.used.len() >= 3, "{preset:?}: {:?}", made.used);
        let alone = alone(&sources, &wish, &made);
        assert!(alone.is_empty(), "{preset:?}: {alone:?}");
    }
}

#[test]
fn songs_of_a_medley_overlap() {
    let friends = friends();
    let wish = Wish {
        preset: Preset::Medley,
        ..Wish::default()
    };
    let made = plan(&friends.songs[..3], &wish, |_| true).unwrap();
    check(&made, "medley");
    let turns = made.sections.iter().flat_map(|section| &section.turns);
    let both = turns.filter(|turn| {
        let songs = [turn.voice, turn.drums, turn.bass, turn.music];
        let mut songs: Vec<usize> = songs.into_iter().flatten().collect();
        songs.sort_unstable();
        songs.dedup();
        songs.len() > 1
    });
    let both: f64 = both.map(|turn| turn.to - turn.from).sum();
    assert!(both > 0.3 * made.duration, "{both} of {} s", made.duration);
}

#[test]
fn songs_far_apart_are_not_strained() {
    let folder = Folder::new("far");
    let store = folder.store();
    let sources = [
        song(&store, "a", 90.0, 0, false, true),
        song(&store, "b", 128.0, 9, true, true),
    ];
    for preset in Preset::ALL {
        let wish = Wish {
            preset,
            seed: 4,
            seconds: Some(70.0),
            ..Wish::default()
        };
        let made = plan(&sources, &wish, |_| true).unwrap();
        check(&made, &format!("{preset:?}"));
        assert!(made.verdict < 0.8, "{preset:?}: {}", made.verdict);
    }
    // Each one at its own tempo, and the beat goes on across the change.
    let wish = Wish {
        preset: Preset::Medley,
        seconds: Some(70.0),
        ..Wish::default()
    };
    let made = plan(&sources, &wish, |_| true).unwrap();
    assert!(made.reasons.contains(&Reason::TempoChanges));
    assert_eq!(made.used, [0, 1]);
    let rendered = render(&sources, &made, &store, "mix", |_| true).unwrap();
    assert!(rendered.peak <= -1.9);
}

#[test]
fn songs_that_were_not_split_take_turns() {
    let folder = Folder::new("whole");
    let store = folder.store();
    let sources = [
        song(&store, "a", 120.0, 0, true, false),
        song(&store, "b", 124.0, 0, true, false),
        song(&store, "c", 88.0, 0, true, false),
    ];
    let wish = Wish {
        seconds: Some(80.0),
        ..Wish::default()
    };
    let made = plan(&sources[..2], &wish, |_| true).unwrap();
    assert!(made.warnings.contains(&Warning::NoParts));
    // One of them carries the other one nearly all the time.
    let turns = made.sections.iter().flat_map(|section| &section.turns);
    let both: f64 = turns
        .filter(|turn| turn.bass != turn.music)
        .map(|turn| turn.to - turn.from)
        .sum();
    assert!(both > 0.6 * made.duration, "{both} of {} s", made.duration);
    let rendered = render(&sources[..2], &made, &store, "mix", |_| true).unwrap();
    assert!(
        rendered.peak <= -1.9 && rendered.loudness > -15.0,
        "{} dBTP, {} LUFS",
        rendered.peak,
        rendered.loudness
    );
    let made = plan(&sources, &wish, |_| true).unwrap();
    assert!(made.reasons.contains(&Reason::TempoChanges) && made.used.len() == 3);
}

#[test]
fn listening_can_be_stopped() {
    let folder = Folder::new("study");
    let store = folder.store();
    let source = song(&store, "a", 128.0, 0, false, true);
    assert!(source.study(&|done| done < 0.3).is_none());
    let details = source.study(&|_| true).unwrap();
    assert!(!details.sings && details.beats.len() == BARS * 4 + 1);
}

/// What people notice first: nobody is interrupted, no drop comes out of nowhere, and not every
/// mashup is made and ends in the same way.
#[test]
fn everybody_may_finish_what_they_say() {
    let folder = Folder::new("sentences");
    let store = folder.store();
    let long = |name: &str, bpm, tonic| sung_in(&store, name, bpm, tonic, [true; 4], true, 16.0);
    let sources = [long("a", 124.0, 0), long("b", 118.0, 5)];
    for source in &sources {
        let lines = &source.study(&|_| true).unwrap().lines;
        assert!(lines.len() > 10, "{} lines", lines.len());
    }
    let (mut stories, mut ends, mut turns) = (Vec::new(), Vec::new(), Vec::new());
    for seed in 0..8 {
        let wish = Wish {
            seed,
            ..Wish::default()
        };
        let made = plan(&sources, &wish, |_| true).unwrap();
        let what = format!("seed {seed}");
        let mut stops = 0;
        for lane in made.lanes.iter().filter(|lane| lane.lead) {
            let view = view::View::new(
                &sources[lane.song].song,
                sources[lane.song].study(&|_| true).unwrap(),
                lane.times,
                true,
            );
            for clip in &lane.clips {
                // Where the voice stops, a sentence of four bars has to be over.
                let words = words(lane);
                let end = clip.at + clip.beats;
                let last = words.iter().rfind(|word| word.0 < end && word.1 > clip.at);
                let Some(last) = last else { continue };
                let own = clip.from + last.1.min(end) - clip.at;
                let time = view.time(own);
                let next = view.lines.iter().find(|line| line.from > time - 0.2);
                let pause = next.map_or(9.0, |next| next.from - time);
                assert!(pause > 0.1, "{what}: cut after {last:?}, {pause} s");
                stops += 1;
            }
        }
        assert!(stops > 1, "{what}");
        let drop = made.sections.iter().find(|part| part.kind == Kind::Drop);
        assert!(drop.unwrap().from > 24.0, "{what}: {:?}", drop);
        let kinds: Vec<Kind> = made.sections.iter().map(|part| part.kind).collect();
        assert!(matches!(kinds[0], Kind::Intro | Kind::Break), "{kinds:?}");
        let pulse = made.pulse();
        let voices = made.sections.iter().flat_map(|part| &part.turns);
        let mut held: Vec<(Option<usize>, f64)> = Vec::new();
        for turn in voices {
            let bars = (pulse.beat(turn.to) - pulse.beat(turn.from)) / 4.0;
            match held.last_mut().filter(|last| last.0 == turn.voice) {
                Some(last) => last.1 += bars,
                None => held.push((turn.voice, bars)),
            }
        }
        let sung = held.iter().filter(|x| x.0.is_some());
        turns.extend(sung.map(|x| x.1));
        stories.push(format!("{kinds:?}"));
        let end = pulse.beat(made.sections[kinds.len() - 1].to);
        ends.push((
            made.effects
                .iter()
                .any(|x| matches!(x, Effect::Impact { at, .. } if *at == end)),
            (made.duration - pulse.time(end)).round() as i32,
        ));
    }
    let mean = turns.iter().sum::<f64>() / turns.len() as f64;
    assert!(mean > 7.0, "voices change every {mean} bars: {turns:?}");
    for list in [
        &mut stories,
        &mut ends.iter().map(|x| format!("{x:?}")).collect(),
    ] {
        list.sort();
        list.dedup();
        assert!(list.len() > 1, "{list:?}");
    }
}

/// Another take of the same words is known for what it is, and whoever answers says a whole phrase.
#[test]
fn what_was_heard_before_is_recognized() {
    let friends = friends();
    let source = &friends.songs[0];
    let known = source.study(&|_| true).unwrap();
    let view = view::View::new(&source.song, known, 1.0, true);
    let is_in = |bars: view::Bars, bar: usize| bars[bar / 64] >> (bar % 64) & 1 == 1;
    // The chords come back after four bars. The melody picks three notes in turn out of eight
    // eighths a bar, so that it is only the same again after twelve.
    let (sung, played) = (view.like(true, 12, 1), view.like(false, 12, 1));
    assert!(is_in(played, 12) && is_in(played, 16) && is_in(played, 24));
    assert!(is_in(sung, 12) && is_in(sung, 24), "{sung:?}");
    assert!(!is_in(sung, 16) && !is_in(sung, 20), "{sung:?}");
    for bar in [13, 14] {
        assert!(!is_in(played, bar) && !is_in(sung, bar), "{bar}");
    }
    // Nobody sings there.
    assert!(!is_in(view.like(true, 12, 1), 4));
    assert_eq!(view.gaps(&[study::REST], 8, 4), 0.0);

    let phrases = view.phrases();
    assert!(phrases.len() > 10);
    for pair in phrases.windows(2) {
        assert!(pair[1].1.from - pair[0].1.to >= 0.2, "{pair:?}");
    }
    // What is heard before everybody else is a sentence as well, or the end of one.
    let calls = view.calls();
    assert!(!calls.is_empty());
    for (_, line, _) in &calls {
        let is_end = |other: &(usize, study::Line)| (other.1.to - line.to).abs() < 1e-6;
        assert!(phrases.iter().any(is_end), "{line:?}");
    }
    let calls = calls.iter().map(|(n, line, _)| (*n, *line));
    let phrases: Vec<(usize, study::Line)> = phrases.iter().copied().chain(calls).collect();
    let mut answers = 0;
    for seed in 0..6 {
        let wish = Wish {
            seed,
            ..Wish::default()
        };
        let made = plan(&friends.songs[..2], &wish, |_| true).unwrap();
        let guests = made.lanes.iter().filter(|lane| lane.guest);
        for lane in guests.filter(|lane| lane.song == 0 && lane.times == 1.0 && lane.tune > -12.0) {
            // Chopped words are quicker than anything that is said.
            for clip in lane.clips.iter().filter(|clip| clip.beats > 2.1) {
                let (from, to) = (view.time(clip.from), view.time(clip.from + clip.beats));
                let near = |(_, line): &&(usize, study::Line)| (line.from - from).abs() < 0.2;
                let mut near = phrases.iter().filter(near);
                let ends = near.any(|(_, line)| (line.to - to).abs() < 0.3);
                assert!(ends, "seed {seed}: {from} to {to} s");
                answers += 1;
            }
        }
    }
    assert!(answers > 0);
}
