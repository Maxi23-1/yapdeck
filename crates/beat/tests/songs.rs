//! Songs made of drums and chords, of which everything is known.

use std::f64::consts::TAU;
use yapdeck_beat::{analyse, detail, Frame, Label, Song, COLUMNS, COLUMN_BYTES};

const RATE: f64 = 48_000.0;

/// Always the same noise.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

#[derive(Clone, Copy)]
struct Part {
    bars: usize,
    drums: bool,
    bass: bool,
    chords: f32,
}

const fn part(bars: usize, drums: bool, bass: bool, chords: f32) -> Part {
    Part {
        bars,
        drums,
        bass,
        chords,
    }
}

const PARTS: [Part; 7] = [
    part(8, false, false, 0.3),
    part(16, true, false, 0.4),
    part(16, true, true, 1.0),
    part(8, false, false, 0.4),
    part(16, true, false, 0.4),
    part(16, true, true, 1.0),
    part(8, false, false, 0.3),
];

fn add(song: &mut [Frame], at: f64, length: f64, mut sound: impl FnMut(f64) -> f32) {
    let first = (at * RATE).round() as usize;
    let count = (length * RATE) as usize;
    for (n, frame) in song.iter_mut().skip(first).take(count).enumerate() {
        let value = sound(n as f64 / RATE);
        *frame = [frame[0] + value, frame[1] + value];
    }
}

/// The song, and when its beats are.
fn play(bpm: f64, offset: f64, semitones: i32, drift: f64) -> (Vec<Frame>, Vec<f64>) {
    let bars: usize = PARTS.iter().map(|part| part.bars).sum();
    let mut noise = Noise(1);
    let mut times = Vec::new();
    let mut now = offset;
    for beat in 0..=bars * 4 {
        times.push(now);
        now += 60.0 / bpm * (1.0 + drift * (beat as f64 / 40.0).sin());
    }
    let mut song = vec![[0.0; 2]; (now * RATE) as usize];
    // A minor: Am, F, Dm, E.
    let chords = [[57, 60, 64], [53, 57, 60], [50, 53, 57], [52, 56, 59]];
    let hertz = |note: i32| 440.0 * 2f64.powf(f64::from(note + semitones - 69) / 12.0);
    let mut bar = 0;
    for part in PARTS {
        for _ in 0..part.bars {
            let starts = &times[bar * 4..=bar * 4 + 4];
            let length = starts[4] - starts[0];
            let chord = chords[bar % 4];
            let swell = |t: f64| ((t / 0.02).min((length - t) / 0.03)).clamp(0.0, 1.0) as f32;
            for note in chord {
                add(&mut song, starts[0], length, |t| {
                    let wave =
                        |n: i32| (TAU * hertz(note) * f64::from(n) * t).sin() as f32 / n as f32;
                    (1..6).map(wave).sum::<f32>() * 0.08 * part.chords * swell(t)
                });
            }
            for beat in 0..4 {
                let (at, half) = (starts[beat], (starts[beat + 1] - starts[beat]) / 2.0);
                if part.bass {
                    add(&mut song, at + half, half, |t| {
                        let wave = (TAU * hertz(chord[0] - 12) * t).sin() as f32;
                        wave * 0.3 * ((t / 0.005).min((half - t) / 0.02)).clamp(0.0, 1.0) as f32
                    });
                }
                if part.drums {
                    add(&mut song, at, 0.3, |t| {
                        let turn = 48.0 * t + 4.0 * (1.0 - (-t / 0.02).exp());
                        (TAU * turn).sin() as f32 * (-t / 0.12).exp() as f32 * 0.6
                    });
                    let mut hat = |at: f64, level: f32, long: f64| {
                        let mut last = 0.0;
                        add(&mut song, at, 0.2, |t| {
                            let x = noise.next();
                            let bright = x - last;
                            last = x;
                            bright * level * (-t / long).exp() as f32
                        });
                    };
                    hat(at + half, 0.12, 0.012);
                    if beat % 2 == 1 {
                        hat(at, 0.25, 0.05);
                    }
                }
            }
            bar += 1;
        }
    }
    (song, times)
}

fn reader(song: &[Frame]) -> impl Fn(i64, &mut [Frame]) + '_ {
    |from, out| {
        for (n, frame) in out.iter_mut().enumerate() {
            let at = usize::try_from(from + n as i64).ok();
            *frame = at.and_then(|at| song.get(at)).copied().unwrap_or_default();
        }
    }
}

fn listen(song: &[Frame]) -> Song {
    analyse(song.len() as i64, reader(song))
}

/// Mean and largest distance from each beat to the nearest one that was found, in seconds.
fn distance(found: &Song, times: &[f64]) -> (f64, f64) {
    let off = times.iter().map(|time| {
        let near = found.beats.iter().map(|beat| f64::from(*beat) - time);
        near.min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(f64::MAX)
    });
    let off: Vec<f64> = off.collect();
    let mean = off.iter().sum::<f64>() / off.len() as f64;
    (mean, off.iter().fold(0.0, |most, x| most.max(x.abs())))
}

#[test]
fn finds_beats_bars_and_key() {
    for (bpm, offset, semitones) in [(126.0, 0.2371, 0), (92.5, 0.6207, 3), (174.0, 0.1503, -2)] {
        let (song, times) = play(bpm, offset, semitones, 0.0);
        let found = listen(&song);
        assert!(
            (f64::from(found.bpm) - bpm).abs() < 0.01,
            "{bpm}: {}",
            found.bpm
        );
        let (mean, most) = distance(&found, &times[..times.len() - 1]);
        assert!(mean.abs() < 0.002 && most < 0.004, "{bpm}: {mean} {most}");
        assert!(found.sure > 0.7, "{bpm}: {}", found.sure);
        let first = f64::from(found.beats[found.downbeat]);
        let bar = 240.0 / bpm;
        let off = (first - offset + bar / 2.0).rem_euclid(bar) - bar / 2.0;
        assert!(off.abs() < 0.01, "{bpm}: a bar begins at {first}");
        let key = found.key.map(|key| (key.tonic, key.minor));
        assert_eq!(
            key,
            Some(((9 + semitones).rem_euclid(12) as u8, true)),
            "{bpm}"
        );
        assert!(found.tuning.abs() < 5.0, "{}", found.tuning);
    }
}

#[test]
fn follows_a_band_that_drifts() {
    let (song, times) = play(118.0, 0.4, 0, 0.03);
    let found = listen(&song);
    // Where there are drums.
    let (mean, most) = distance(&found, &times[34..154]);
    assert!(mean.abs() < 0.01 && most < 0.04, "{mean} {most}");
}

#[test]
fn finds_the_parts() {
    let (song, times) = play(126.0, 0.2371, 0, 0.0);
    let found = listen(&song);
    let mut bar = 0;
    let mut edges = vec![times[0]];
    for part in PARTS {
        bar += part.bars;
        edges.push(times[bar * 4]);
    }
    let starts: Vec<f64> = found.sections.iter().map(|part| part.from).collect();
    let near = |time: f64, all: &[f64]| all.iter().any(|x| (x - time).abs() < 0.05);
    let hit = edges[..7]
        .iter()
        .filter(|time| near(**time, &starts))
        .count();
    let labels: Vec<_> = found
        .sections
        .iter()
        .map(|p| (p.from, p.to, p.label, p.energy))
        .collect();
    assert!(hit >= 6 && starts.len() <= 11, "{edges:?} {labels:?}");
    for part in &found.sections {
        let is_loud = [2, 5]
            .iter()
            .any(|n| part.from > edges[*n] - 0.1 && part.to < edges[n + 1] + 0.1);
        assert_eq!(part.label == Label::Peak, is_loud, "{labels:?}");
        assert!((0.0..=1.0).contains(&part.energy) && (0.0..=1.0).contains(&part.voice));
    }
    assert_eq!(found.sections[0].label, Label::Intro, "{labels:?}");
    assert_eq!(
        found.sections.last().map(|part| part.label),
        Some(Label::Outro),
        "{labels:?}"
    );
    assert!(found
        .sections
        .windows(2)
        .all(|pair| pair[0].to == pair[1].from));
}

#[test]
fn tells_drums_apart_in_every_beat() {
    let (song, _) = play(126.0, 0.2371, 0, 0.0);
    let found = listen(&song);
    let detail = detail(&found, song.len() as i64, reader(&song));
    assert_eq!(detail.beats.len(), found.beats.len());
    // Drums and bass play in bars 24 to 40, with cymbals between the beats.
    let first = found
        .beats
        .iter()
        .position(|beat| f64::from(*beat) > 0.2 + 100.0 * 60.0 / 126.0);
    let beats = &detail.beats[first.unwrap_or_default()..][..40];
    for beat in beats {
        assert!(beat.hits[0][0] > 0.2, "{:?}", beat.hits[0]);
        assert!(
            beat.hits[2][6] > 0.2 && beat.hits[2][3] == 0.0,
            "{:?}",
            beat.hits[2]
        );
    }
    assert!(beats[0].loud > detail.beats[8].loud + 6.0);
}

#[test]
fn is_calm_without_music() {
    let mut noise = Noise(7);
    let silence = vec![[0.0; 2]; 480_000];
    let hiss: Vec<Frame> = (0..1_440_000)
        .map(|_| [noise.next() * 0.3, noise.next() * 0.3])
        .collect();
    let tone: Vec<Frame> = (0..960_000)
        .map(|n| [(TAU * 440.0 * n as f64 / RATE).sin() as f32 * 0.5; 2])
        .collect();
    let click = [vec![[1.0; 2]; 1], vec![[0.0; 2]; 9999]].concat();
    for (name, song) in [
        ("silence", &silence[..]),
        ("nothing", &[][..]),
        ("one frame", &silence[..1]),
        ("a second", &hiss[..48_000]),
        ("hiss", &hiss),
        ("tone", &tone),
        ("click", &click),
    ] {
        let found = listen(song);
        assert!(
            found.beats.is_empty(),
            "{name}: {} {}",
            found.bpm,
            found.sure
        );
        assert_eq!(
            found.wave.len(),
            (song.len() * COLUMNS).div_ceil(48_000) * COLUMN_BYTES,
            "{name}"
        );
        assert!(
            found.sections.iter().all(|part| part.to > part.from),
            "{name}"
        );
        assert!(
            found.start <= found.end && found.end <= found.duration + 0.02,
            "{name}"
        );
        assert!(
            found.loudness.is_finite() && found.sure.is_finite(),
            "{name}"
        );
        assert!(detail(&found, song.len() as i64, reader(song))
            .beats
            .is_empty());
        assert!(serde_json::to_string(&found).is_ok());
    }
}
