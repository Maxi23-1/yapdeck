//! Mixes and drops, measured in what is heard: two made-up songs whose beats, basses and chords can
//! be told apart by their pitch.

use std::{collections::HashMap, f64::consts::TAU, fs, path::PathBuf, sync::Arc};
use yapdeck_beat::{Label, Section, Song};
use yapdeck_dsp::{Filter, Shape};
use yapdeck_studio::{
    dj::{self, Drop, Dropped, Error, Join, Kind, Mixed, Names, Note, Songs, Style},
    render, Clip, Frame, Live, Media, PartOf, Project, Region, Store, Tempo, Track,
};

const RATE: f64 = 48_000.0;
/// Clicks on the beat, bass and chord of both songs, in hertz.
const OLD: [f64; 3] = [3000.0, 50.0, 500.0];
const NEW: [f64; 3] = [7000.0, 85.0, 800.0];

struct Room {
    folder: PathBuf,
    store: Arc<Store>,
    songs: Songs,
}

impl std::ops::Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn song(bpm: f64, bars: usize) -> Song {
    const FIRST: f64 = 0.4;
    let beat = 60.0 / bpm;
    let seconds = FIRST + (bars * 4) as f64 * beat;
    let section = |from: usize, to: usize, energy: f32, label: Label| Section {
        from: FIRST + (from * 4) as f64 * beat,
        to: FIRST + (to * 4) as f64 * beat,
        energy,
        voice: 0.0,
        label,
    };
    Song {
        duration: seconds,
        bpm: bpm as f32,
        beats: (0..bars * 4)
            .map(|n| (FIRST + n as f64 * beat) as f32)
            .collect(),
        sure: 0.9,
        loudness: -14.0,
        start: 0.0,
        end: seconds,
        sections: vec![
            section(0, 8, 0.6, Label::Intro),
            section(8, 16, 0.7, Label::Verse),
            section(16, 32, 1.0, Label::Peak),
            section(32, bars, 0.6, Label::Outro),
        ],
        ..Song::default()
    }
}

fn sound(song: &Song, voices: [f64; 3]) -> Vec<Frame> {
    let beats: Vec<usize> = song
        .beats
        .iter()
        .map(|at| (f64::from(*at) * RATE) as usize)
        .collect();
    let mut audio: Vec<Frame> = (0..(song.duration * RATE) as usize)
        .map(|n| {
            let t = n as f64 / RATE;
            let bass = (t * voices[1] * TAU).sin() * 0.25;
            let chord = (t * voices[2] * TAU).sin() * 0.1;
            [(bass + chord) as f32; 2]
        })
        .collect();
    for beat in beats {
        for n in 0..480 {
            let t = n as f64 / RATE;
            let click = (t * voices[0] * TAU).sin() * (-t / 0.003).exp() * 0.3;
            if let Some(frame) = audio.get_mut(beat + n) {
                *frame = frame.map(|x| x + click as f32);
            }
        }
    }
    audio
}

impl Room {
    fn new(name: &str, old: f64, new: f64) -> Self {
        let name = format!("yapdeck-dj-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let store = Arc::new(Store::new(folder.clone()).unwrap());
        let mut songs = Songs::new();
        for (id, bpm, voices) in [("old", old, OLD), ("new", new, NEW)] {
            let song = song(bpm, 48);
            let audio = sound(&song, voices);
            store.write(id, |out| out.push(&audio)).unwrap();
            songs.insert(id.into(), Arc::new(song));
        }
        Self {
            folder,
            store,
            songs,
        }
    }

    /// Both songs one after the other on one track, with a sound of the user's on top of the
    /// second one and one after it.
    fn project(&self) -> Project {
        let media = |id: &str, duration: f64| Media {
            id: id.into(),
            name: id.into(),
            duration,
            ..Media::default()
        };
        let (old, new) = (self.songs["old"].duration, self.songs["new"].duration);
        Project {
            media: vec![media("old", old), media("new", new)],
            tracks: vec![
                track(
                    "one",
                    vec![clip("a", "old", 0.0, old), clip("b", "new", old, new)],
                ),
                track(
                    "two",
                    vec![
                        clip("on", "horn", old + 30.0, 1.0),
                        clip("after", "horn", old + new + 2.0, 1.0),
                    ],
                ),
            ],
            ..Project::default()
        }
    }

    fn mix(&self, project: &Project, join: Join) -> Result<Mixed, Error> {
        let row = ["a".to_owned(), "b".to_owned()];
        let mut count = 0;
        let mut new_id = || {
            count += 1;
            format!("made{count}")
        };
        dj::mix(
            project,
            &self.songs,
            &row,
            &[join],
            &Names::new(),
            &mut new_id,
        )
    }

    fn drop(&self, project: &Project, at: f64, kind: Kind, beats: f64) -> Result<Dropped, Error> {
        let mut count = 0;
        let mut new_id = || {
            count += 1;
            format!("made{count}")
        };
        let wish = Drop {
            at,
            kind,
            beats,
            clips: Vec::new(),
            jump: false,
        };
        dj::drop(project, &self.songs, &wish, &Names::new(), &mut new_id)
    }

    fn hear(&self, project: &Project, extras: &[dj::Extra], from: f64, to: f64) -> Vec<Frame> {
        for extra in extras {
            extra.make(&self.store).unwrap();
        }
        for clip in clips(project) {
            if clip.media != "horn" {
                let made = self.store.make_variant(&clip.media, clip.speed, clip.pitch);
                made.unwrap();
            }
        }
        let live = Arc::new(Live::new(project.clone(), self.store.clone()));
        let region = Region {
            from,
            to,
            looped: false,
        };
        let mut audio = Vec::new();
        render(live, Some(region), |block| {
            audio.extend_from_slice(block);
            Ok(())
        })
        .unwrap();
        audio
    }
}

fn track(id: &str, clips: Vec<Clip>) -> Track {
    Track {
        id: id.into(),
        clips,
        ..Track::default()
    }
}

fn clip(id: &str, media: &str, start: f64, length: f64) -> Clip {
    Clip {
        id: id.into(),
        media: media.into(),
        start,
        length,
        ..Clip::default()
    }
}

fn clips(project: &Project) -> impl Iterator<Item = &Clip> {
    project.tracks.iter().flat_map(|track| &track.clips)
}

fn with(style: Style) -> Join {
    Join {
        style: Some(style),
        ..Join::default()
    }
}

/// How loud a tone is in each tenth of a second.
fn tone(audio: &[Frame], hertz: f64) -> Vec<f64> {
    audio
        .as_chunks::<4800>()
        .0
        .iter()
        .map(|piece| {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, frame) in piece.iter().enumerate() {
                let turn = TAU * hertz * n as f64 / RATE;
                let window = (std::f64::consts::PI * n as f64 / 4800.0).sin();
                re += f64::from(frame[0]) * turn.cos() * window;
                im += f64::from(frame[0]) * turn.sin() * window;
            }
            (re * re + im * im).sqrt() / 1528.0
        })
        .collect()
}

/// Moments of the clicks of one song, in seconds.
fn clicks(audio: &[Frame], hertz: f64) -> Vec<f64> {
    let mut filters = [
        Filter::new(Shape::HighPass, RATE as f32, hertz as f32 * 0.75, 0.7, 0.0),
        Filter::new(Shape::HighPass, RATE as f32, hertz as f32 * 0.75, 0.7, 0.0),
        Filter::new(Shape::LowPass, RATE as f32, hertz as f32 * 1.3, 0.7, 0.0),
        Filter::new(Shape::LowPass, RATE as f32, hertz as f32 * 1.3, 0.7, 0.0),
        Filter::new(Shape::LowPass, RATE as f32, hertz as f32 * 1.3, 0.7, 0.0),
    ];
    let heard: Vec<f32> = audio
        .iter()
        .map(|frame| filters.iter_mut().fold(frame[0], |x, f| f.next(x)).abs())
        .collect();
    // In windows of a quarter of a second, everything against the loudest there. A stretched click
    // has less than half of the edge of its neighbours at worst.
    let mut found: Vec<f64> = Vec::new();
    for (piece, window) in heard.chunks(12_000).enumerate() {
        let from = (piece * 12_000).saturating_sub(12_000);
        let to = (piece * 12_000 + 24_000).min(heard.len());
        let top = heard[from..to].iter().copied().fold(0.0, f32::max);
        for (n, x) in window.iter().enumerate() {
            let at = (piece * 12_000 + n) as f64 / RATE;
            if top > 0.01 && *x > top * 0.3 && found.last().is_none_or(|last| at > last + 0.2) {
                found.push(at);
            }
        }
    }
    found
}

fn rms(audio: &[Frame]) -> f64 {
    let sum: f64 = audio.iter().flatten().map(|x| f64::from(x * x)).sum();
    (sum / (2 * audio.len().max(1)) as f64).sqrt()
}

#[test]
fn both_songs_are_on_the_beat_of_each_other() {
    for (name, old, new) in [
        ("near", 124.0, 128.0),
        ("half", 140.0, 72.0),
        ("same", 120.0, 120.0),
    ] {
        let room = Room::new(&format!("beats-{name}"), old, new);
        let project = room.project();
        for style in [Style::Smooth, Style::Bass, Style::Filter] {
            let mixed = room.mix(&project, with(style)).unwrap();
            let join = &mixed.joins[0];
            assert!(join.beats >= 16.0, "{name} {style:?}: {join:?}");
            let audio = room.hear(&mixed.project, &mixed.extras, join.from, join.to);
            let (a, b) = (clicks(&audio, OLD[0]), clicks(&audio, NEW[0]));
            let mut met = 0;
            for at in &b {
                let near = a
                    .iter()
                    .map(|other| (other - at).abs())
                    .fold(f64::MAX, f64::min);
                // At its very ends one of them is too quiet to be found.
                if near < 0.1 {
                    met += 1;
                    assert!(
                        near < 0.005,
                        "{name} {style:?}: {:.1} ms at {at}",
                        near * 1e3
                    );
                }
            }
            let expected = join.beats * if new < old * 0.7 { 0.5 } else { 1.0 };
            assert!(f64::from(met) > expected * 0.6, "{name} {style:?}: {met}");
        }
    }
}

#[test]
fn there_is_no_hole_and_only_one_bass() {
    let room = Room::new("levels", 124.0, 128.0);
    let project = room.project();
    let alone = rms(&room.hear(&project, &[], 20.0, 24.0));
    for style in [
        Style::Smooth,
        Style::Bass,
        Style::Filter,
        Style::Cut,
        Style::Echo,
    ] {
        let mixed = room.mix(&project, with(style)).unwrap();
        let join = &mixed.joins[0];
        let audio = room.hear(
            &mixed.project,
            &mixed.extras,
            join.from - 4.0,
            join.to + 6.0,
        );
        for (n, piece) in audio.as_chunks::<24_000>().0.iter().enumerate() {
            let (level, at) = (rms(piece) / alone, n as f64 / 2.0);
            // An echo gets thin just before the new song comes, and that is what makes it land.
            let thin =
                style == Style::Echo && (0.0..2.0).contains(&(join.to - join.from + 4.0 - at));
            let least = if thin { 0.3 } else { 0.5 };
            assert!(
                (least..1.7).contains(&level),
                "{style:?} {level:.2} at {at}"
            );
        }
        let (old, new) = (tone(&audio, OLD[1]), tone(&audio, NEW[1]));
        let top = old.iter().chain(&new).copied().fold(0.0, f64::max);
        for (n, (old, new)) in old.iter().zip(&new).enumerate() {
            let both = old.min(*new) / top;
            assert!(
                both < 0.45,
                "{style:?}: two basses, {both:.2} at {}",
                n as f64 / 10.0
            );
        }
    }
}

#[test]
fn the_new_song_goes_back_to_its_own_tempo_without_a_gap() {
    let room = Room::new("back", 120.0, 126.0);
    let mixed = room.mix(&room.project(), with(Style::Smooth)).unwrap();
    let join = &mixed.joins[0];
    assert!(join.back && (join.tempo - 120.0 / 126.0).abs() < 1e-3);
    let song = clips(&mixed.project).filter(|clip| clip.media != "old" && clip.media != "horn");
    let last = song.max_by(|a, b| a.start.total_cmp(&b.start)).unwrap();
    assert_eq!((last.media.as_str(), last.speed), ("new", 1.0));
    let audio = room.hear(&mixed.project, &mixed.extras, join.to, last.start + 10.0);
    let found = clicks(&audio, NEW[0]);
    let gaps: Vec<f64> = found.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(gaps.len() > 60);
    for (n, gap) in gaps.iter().enumerate() {
        assert!((0.470..0.506).contains(gap), "beat {n} takes {gap}");
    }
    assert!((gaps[2] - 0.5).abs() < 0.004 && (gaps[gaps.len() - 3] - 60.0 / 126.0).abs() < 0.004);
}

#[test]
fn a_project_with_a_tempo_stays_in_it() {
    let room = Room::new("tempo", 120.0, 126.0);
    let project = Project {
        tempo: Some(Tempo {
            bpm: 120.0,
            start: 0.4,
        }),
        ..room.project()
    };
    for style in [Style::Smooth, Style::Riser] {
        let join = &room.mix(&project, with(style)).unwrap().joins[0];
        assert!(!join.back && (join.tempo - 120.0 / 126.0).abs() < 1e-3);
    }
}

#[test]
fn what_lies_on_a_song_and_after_it_goes_along() {
    let room = Room::new("along", 124.0, 128.0);
    let project = room.project();
    let join = Join {
        back: Some(false),
        ..with(Style::Smooth)
    };
    let mixed = room.mix(&project, join).unwrap();
    let find = |project: &Project, id: &str| clips(project).find(|clip| clip.id == id).cloned();
    let (song, on) = (
        find(&mixed.project, "b").unwrap(),
        find(&mixed.project, "on").unwrap(),
    );
    // It was 30 seconds into the song.
    let moment = song.from + (on.start - song.start) * song.speed;
    assert!((moment - 30.0).abs() < 0.01, "{moment}");
    // On the way back to its own tempo the song gets there a little earlier.
    let gliding = room.mix(&project, with(Style::Smooth)).unwrap();
    assert!(gliding.joins[0].back);
    let sooner = on.start - find(&gliding.project, "on").unwrap().start;
    assert!((0.02..0.1).contains(&sooner), "{sooner}");
    let end = clips(&mixed.project)
        .filter(|clip| clip.media == "new")
        .map(Clip::end)
        .fold(0.0, f64::max);
    let after = find(&mixed.project, "after").unwrap();
    assert!((after.start - end - 2.0).abs() < 0.001);
    // The old song is where it was, and the new one on a track of its own.
    assert_eq!(find(&mixed.project, "a").unwrap().start, 0.0);
    assert_eq!(mixed.project.tracks[1].clips[0].id, "b");
}

#[test]
fn every_way_works_and_big_moments_have_a_breath_before_them() {
    let room = Room::new("ways", 124.0, 128.0);
    let project = room.project();
    let alone = rms(&room.hear(&project, &[], 20.0, 24.0));
    let styles = [
        Style::Smooth,
        Style::Bass,
        Style::Filter,
        Style::Echo,
        Style::Wash,
        Style::Riser,
        Style::Epic,
        Style::Tape,
        Style::Cut,
    ];
    for style in styles {
        let mixed = room.mix(&project, with(style)).unwrap();
        let join = &mixed.joins[0];
        let audio = room.hear(&mixed.project, &mixed.extras, join.to - 1.0, join.to + 2.0);
        let after = rms(&audio[50_000..]);
        assert!(after > alone * 0.7, "{style:?}: {after} after it");
        if matches!(style, Style::Riser | Style::Epic) {
            let breath = rms(&audio[27_000..46_000]);
            assert!(breath < alone * 0.05, "{style:?}: {breath} before it");
        }
        // Both bars and basses belong to the new song by now.
        let old = tone(&audio[72_000..], OLD[1]);
        assert!(old.iter().all(|level| *level < 0.03), "{style:?}: {old:?}");
        for clip in clips(&mixed.project) {
            let known = mixed
                .project
                .media
                .iter()
                .any(|media| media.id == clip.media);
            assert!(known || clip.media == "horn", "{}", clip.media);
        }
    }
    let best = room.mix(&project, with(Style::Epic)).unwrap();
    let song = clips(&best.project)
        .find(|clip| clip.media == "new")
        .unwrap();
    let landing = song.from + (best.joins[0].to - song.start) * song.speed;
    let peak = room.songs["new"].sections[2].from;
    assert!((landing - peak).abs() < 0.02, "{landing} is not {peak}");
}

#[test]
fn a_quiet_beginning_lies_under_the_end_of_the_old_song() {
    let mut room = Room::new("quiet", 124.0, 128.0);
    let mut song = (*room.songs["new"]).clone();
    // Enough to take over in the verse, but not for a build-up to land on.
    (song.sections[0].energy, song.sections[1].energy) = (0.2, 0.6);
    let (verse, peak) = (song.sections[1].from, song.sections[2].from);
    room.songs.insert("new".into(), Arc::new(song));
    let project = room.project();
    let lands = |join: Join| {
        let mixed = room.mix(&project, join).unwrap();
        let song = clips(&mixed.project)
            .find(|clip| clip.media == "new")
            .unwrap();
        let join = mixed.joins[0].clone();
        let moment = song.from + (join.to - song.start) * song.speed;
        (moment, song.from, join.notes.contains(&Note::Skipped))
    };
    for (style, part) in [
        (Style::Bass, verse),
        (Style::Echo, verse),
        (Style::Cut, verse),
        (Style::Riser, peak),
    ] {
        let (moment, _, skipped) = lands(with(style));
        assert!((moment - part).abs() < 0.02, "{style:?}: {moment}, {part}");
        assert!(skipped, "{style:?}");
        // From the very beginning, if somebody wants it like that.
        let whole = Join {
            best: Some(false),
            ..with(style)
        };
        let (_, from, skipped) = lands(whole);
        assert!(from < 0.5 && !skipped, "{style:?}: {from}");
    }
    // All of it fits under a way that is as long as the beginning.
    let (moment, from, skipped) = lands(with(Style::Smooth));
    assert!((moment - verse).abs() < 0.02 && from < 0.5 && !skipped);
}

#[test]
fn a_song_that_is_apart_changes_hands_part_by_part() {
    let room = Room::new("parts", 124.0, 124.0);
    let mut project = room.project();
    let parts = |id: &str, song: &str, project: &mut Project| {
        let from = clips(project).find(|clip| clip.id == id).unwrap().clone();
        for track in &mut project.tracks {
            track.clips.retain(|clip| clip.id != id);
        }
        for part in 0..4u8 {
            let media = format!("{song}-{part}");
            project.media.push(Media {
                id: media.clone(),
                duration: from.length,
                part: Some(PartOf {
                    song: song.into(),
                    part,
                }),
                ..Media::default()
            });
            let id = if part == 0 {
                id.to_owned()
            } else {
                format!("{id}{part}")
            };
            let piece = Clip {
                id: id.clone(),
                media,
                ..from.clone()
            };
            project
                .tracks
                .push(track(&format!("{id}-track"), vec![piece]));
        }
    };
    assert_eq!(
        room.mix(&project, with(Style::Singer)).unwrap_err(),
        Error::NeedsParts
    );
    parts("a", "old", &mut project);
    parts("b", "new", &mut project);
    let mixed = room.mix(&project, with(Style::Singer)).unwrap();
    let level = |id: &str, at: f64| {
        let clip = clips(&mixed.project).find(|clip| clip.id == id).unwrap();
        let inside = at - clip.start;
        let next = clip.points.iter().position(|point| point.0 > inside);
        match (clip.points.is_empty(), next) {
            (true, _) => 1.0,
            (_, None) => clip.points[clip.points.len() - 1].1,
            (_, Some(0)) => clip.points[0].1,
            (_, Some(next)) => {
                let (a, b) = (clip.points[next - 1], clip.points[next]);
                a.1 + (b.1 - a.1) * ((inside - a.0) / (b.0 - a.0)) as f32
            }
        }
    };
    let join = &mixed.joins[0];
    let middle = (join.from + join.to) / 2.0;
    assert_eq!((level("a", middle), level("b", middle)), (1.0, 0.0));
    assert!(level("a1", middle) < 0.01 && level("b1", middle) > 0.9);
    assert!(level("a2", middle) < 0.01 && level("b2", middle) > 0.9);
}

#[test]
fn songs_that_do_not_fit_are_mixed_all_the_same() {
    let mut room = Room::new("odd", 100.0, 124.0);
    let project = room.project();
    let mixed = room.mix(&project, with(Style::Smooth)).unwrap();
    assert_eq!(mixed.joins[0].notes, [Note::FarTempo]);
    assert_eq!((mixed.joins[0].beats, mixed.joins[0].tempo), (4.0, 1.0));

    // One of them has no beat at all, runs backwards, and faded out.
    room.songs.insert(
        "old".into(),
        Arc::new(Song {
            beats: Vec::new(),
            sure: 0.0,
            sections: Vec::new(),
            ..(*room.songs["old"]).clone()
        }),
    );
    let mut project = room.project();
    let song = &mut project.tracks[0].clips[0];
    (song.reverse, song.fade_out) = (true, 5.0);
    for style in [Style::Smooth, Style::Epic, Style::Echo, Style::Tape] {
        let mixed = room.mix(&project, with(style)).unwrap();
        let join = &mixed.joins[0];
        assert!(join.notes.contains(&Note::NoBeat));
        let audio = room.hear(
            &mixed.project,
            &mixed.extras,
            join.from - 2.0,
            join.to + 4.0,
        );
        assert!(rms(&audio[audio.len() - 96_000..]) > 0.1, "{style:?}");
    }

    // Snippets
    let mut project = room.project();
    (
        project.tracks[0].clips[0].length,
        project.tracks[0].clips[1].start,
    ) = (6.0, 6.0);
    project.tracks[0].clips[1].length = 5.0;
    assert!(room.mix(&project, Join::default()).is_ok());
    project.tracks[0].clips[0].length = 0.5;
    assert_eq!(
        room.mix(&project, Join::default()).unwrap_err(),
        Error::TooShort
    );
}

#[test]
fn a_row_of_songs_becomes_one_set() {
    let room = Room::new("row", 124.0, 128.0);
    let mut project = room.project();
    let end = project.tracks[0].clips[1].end();
    let mut third = clip("c", "old", end, room.songs["old"].duration);
    third.gain = 0.5;
    project.tracks[0].clips.push(third);
    let row = ["a", "b", "c"].map(str::to_owned);
    let mut count = 0;
    let mut new_id = || {
        count += 1;
        format!("made{count}")
    };
    let names = HashMap::from([("effects".to_owned(), "Effects".to_owned())]);
    let joins = [with(Style::Smooth), with(Style::Riser)];
    let mixed = dj::mix(&project, &room.songs, &row, &joins, &names, &mut new_id).unwrap();
    let [first, second] = &mixed.joins[..] else {
        panic!("two ways");
    };
    assert!(first.to < second.from);
    // It was half as loud as the others.
    assert!((second.level - 6.0).abs() < 0.2, "{}", second.level);
    assert_eq!(mixed.project.tracks.last().unwrap().name, "Effects");
    // The third one has room again next to the first.
    assert!(mixed.project.tracks[0]
        .clips
        .iter()
        .any(|clip| clip.id == "c"));
    let audio = room.hear(
        &mixed.project,
        &mixed.extras,
        second.to + 1.0,
        second.to + 3.0,
    );
    assert!(tone(&audio, OLD[1]).iter().all(|level| *level > 0.15));
}

#[test]
fn drops_hold_their_breath_and_hit_on_the_beat() {
    let room = Room::new("drop", 124.0, 128.0);
    let project = room.project();
    let song = &room.songs["old"];
    let peak = song.sections[2].from;
    let plain = rms(&room.hear(&project, &[], peak + 0.1, peak + 4.0));
    let kinds = [
        Kind::Riser,
        Kind::Snare,
        Kind::Stutter,
        Kind::Tape,
        Kind::Double,
        Kind::Filter,
        Kind::Echo,
        Kind::Spin,
        Kind::Gate,
        Kind::Heart,
        Kind::Siren,
    ];
    for kind in kinds {
        for beats in [4.0, 8.0, 16.0] {
            // A little off, as a hand would be.
            let done = room.drop(&project, peak + 0.21, kind, beats).unwrap();
            assert!(
                (done.at - peak).abs() < 0.001,
                "{kind:?}: {} {peak}",
                done.at
            );
            assert_eq!(done.beats, beats);
            let audio = room.hear(&done.project, &done.extras, done.at - 1.0, done.until + 6.0);
            let breath = rms(&audio[48_000 - 9_000..48_000 - 1_000]);
            assert!(breath < plain * 0.05, "{kind:?} {beats}: {breath}");
            let hit = rms(&audio[48_000..48_000 + 9_600]);
            assert!(
                hit > plain * 1.15,
                "{kind:?} {beats}: {hit} against {plain}"
            );
            // The beat is where it was, and in the end so is everything else.
            let found = clicks(&audio, OLD[0]);
            assert!(found.iter().any(|at| (at - 1.0).abs() < 0.003), "{kind:?}");
            let rest = rms(&audio[audio.len() - 96_000..]);
            assert!((rest / plain - 1.0).abs() < 0.1, "{kind:?}: {rest} {plain}");
        }
    }
    assert_eq!(
        room.drop(&project, peak, Kind::Vocal, 8.0).unwrap_err(),
        Error::NeedsParts
    );
    // The first beat has nothing before it.
    assert_eq!(
        room.drop(&project, 0.5, Kind::Riser, 8.0).unwrap_err(),
        Error::TooShort
    );
}

#[test]
fn a_drop_can_go_on_with_the_best_part() {
    let room = Room::new("jump", 124.0, 128.0);
    let project = room.project();
    let song = &room.songs["old"];
    let (verse, peak) = (song.sections[1].from, song.sections[2].from);
    let mut count = 0;
    let mut new_id = || {
        count += 1;
        format!("made{count}")
    };
    let wish = Drop {
        at: verse,
        kind: Kind::Riser,
        beats: 8.0,
        clips: Vec::new(),
        jump: true,
    };
    let done = dj::drop(&project, &room.songs, &wish, &Names::new(), &mut new_id).unwrap();
    assert!(done.jumped);
    let on_beat = |clip: &&Clip| clip.media == "old" && (clip.start - done.at).abs() < 0.001;
    let next = clips(&done.project).find(on_beat).unwrap();
    assert!((next.from - peak).abs() < 0.001);
    let by = peak - verse;
    let b = clips(&done.project).find(|clip| clip.id == "b").unwrap();
    assert!((b.start - (song.duration - by)).abs() < 0.001);
}

#[test]
fn good_moments_are_where_the_best_parts_begin() {
    let room = Room::new("moments", 124.0, 128.0);
    let project = room.project();
    let found = dj::moments(&project, &room.songs);
    let (old, new) = (&room.songs["old"], &room.songs["new"]);
    let expected = [old.sections[2].from, old.duration + new.sections[2].from];
    assert_eq!(found.len(), 2);
    for (found, expected) in found.iter().zip(expected) {
        assert!((found.at - expected).abs() < 0.001);
    }
}
