//! Plays, exports and repairs real projects.

use std::{fs, path::PathBuf, sync::Arc};
use yapdeck_dsp::EffectConfig;
use yapdeck_engine::{decode_all, Stream};
use yapdeck_studio::{
    export, render,
    tools::{self, Part, Stretch},
    Clip, Format, Frame, Live, Mixer, Pcm, Project, Region, Store, Track,
};

const RATE: usize = 48_000;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("yapdeck-studio-{name}-{}", std::process::id());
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

fn tone(hertz: f32, level: f32, seconds: f32) -> Vec<Frame> {
    let step = hertz * std::f32::consts::TAU / RATE as f32;
    (0..(seconds * RATE as f32) as usize)
        .map(|i| [(i as f32 * step).sin() * level; 2])
        .collect()
}

fn noise(level: f32, seconds: f32) -> Vec<Frame> {
    let mut state = 1u32;
    (0..(seconds * RATE as f32) as usize)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            [(state as f32 / u32::MAX as f32 - 0.5) * 2.0 * level; 2]
        })
        .collect()
}

fn keep(store: &Store, name: &str, audio: &[Frame]) -> Arc<Pcm> {
    store.write(name, |writer| writer.push(audio)).unwrap()
}

fn clip(media: &str, start: f64, from: f64, length: f64) -> Clip {
    Clip {
        id: format!("{media}{start}"),
        media: media.into(),
        start,
        from,
        length,
        ..Clip::default()
    }
}

fn project(clips: Vec<Clip>) -> Project {
    Project {
        tracks: vec![Track {
            id: "t".into(),
            clips,
            ..Track::default()
        }],
        ..Project::default()
    }
}

fn run(project: Project, store: Store, region: Option<Region>) -> Vec<Frame> {
    let mut audio = Vec::new();
    render(Arc::new(Live::new(project, store)), region, |block| {
        audio.extend_from_slice(block);
        Ok(())
    })
    .unwrap();
    audio
}

fn rms(audio: &[Frame]) -> f32 {
    let sum: f32 = audio.iter().flatten().map(|x| x * x).sum();
    (sum / (audio.len() * 2) as f32).sqrt()
}

fn all(pcm: &Pcm) -> Vec<Frame> {
    let mut audio = vec![[0.0; 2]; pcm.frames() as usize];
    pcm.read(0, &mut audio);
    audio
}

fn farthest(a: &[Frame], b: &[Frame]) -> f32 {
    let pairs = a.iter().flatten().zip(b.iter().flatten());
    pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn a_clip_sounds_like_its_recording_wherever_it_is_cut() {
    let folder = Folder::new("plain");
    let audio = tone(330.0, 0.5, 2.0);
    let whole = {
        let store = folder.store();
        keep(&store, "a", &audio);
        run(project(vec![clip("a", 0.5, 0.0, 2.0)]), store, None)
    };
    assert_eq!(rms(&whole[..RATE / 2 - 1]), 0.0);
    let heard = &whole[RATE / 2..][..audio.len()];
    assert!(
        farthest(
            &heard[200..audio.len() - 200],
            &audio[200..audio.len() - 200]
        ) < 1e-5
    );

    let halves = vec![clip("a", 0.5, 0.0, 0.8), clip("a", 1.3, 0.8, 1.2)];
    let cut = run(project(halves), folder.store(), None);
    assert!(farthest(&whole, &cut) < 1e-5);

    let stretch = Region {
        from: 1.0,
        to: 1.5,
        looped: false,
    };
    let part = run(
        project(vec![clip("a", 0.5, 0.0, 2.0)]),
        folder.store(),
        Some(stretch),
    );
    assert_eq!(part.len(), RATE / 2);
    assert!(farthest(&part[100..], &whole[RATE + 100..][..RATE / 2 - 100]) < 1e-5);
}

#[test]
fn effects_do_not_shift_anything_in_time() {
    let folder = Folder::new("latency");
    let audio = tone(440.0, 0.4, 1.0);
    keep(&folder.store(), "a", &audio);
    // At no strength this one is a plain delay.
    let late = EffectConfig {
        kind: "denoise".into(),
        enabled: true,
        params: [("strength".to_owned(), 0.0)].into(),
    };
    let mut project = project(vec![clip("a", 0.25, 0.0, 1.0)]);
    project.effects = vec![late.clone()];
    project.tracks[0].effects = vec![late.clone()];
    project.tracks[0].clips[0].effects = vec![late];
    let heard = run(project, folder.store(), None);
    let heard = &heard[RATE / 4..][..RATE];
    let error = farthest(&heard[1000..RATE - 1000], &audio[1000..RATE - 1000]);
    assert!(error < 0.01, "{error}");
}

#[test]
fn backwards_and_other_speeds() {
    let folder = Folder::new("speed");
    let mut audio = tone(200.0, 0.5, 1.0);
    audio.extend(tone(200.0, 0.1, 1.0));
    keep(&folder.store(), "a", &audio);
    let backwards = Clip {
        reverse: true,
        ..clip("a", 0.0, 0.0, 2.0)
    };
    let heard = run(project(vec![backwards]), folder.store(), None);
    assert!(rms(&heard[..RATE - 100]) < 0.1 && rms(&heard[RATE + 100..2 * RATE]) > 0.3);

    let fast = || Clip {
        speed: 2.0,
        ..clip("a", 0.0, 1.0, 0.5)
    };
    // First with a stand-in, then with the real thing.
    for ready in [false, true] {
        let store = folder.store();
        if ready {
            store.make_variant("a", 2.0, 0.0).unwrap();
        }
        let heard = run(project(vec![fast()]), store, None);
        let level = rms(&heard[2000..RATE / 2 - 2000]);
        assert!((level - 0.0707).abs() < 0.012, "{level}, ready: {ready}");
        let rest = heard.get(RATE / 2 + 100..).unwrap_or_default();
        assert!(rest.iter().all(|frame| frame[0].abs() < 0.01));
    }
}

#[test]
fn levels_change_while_playing_and_moves_are_smooth() {
    let folder = Folder::new("live");
    let store = folder.store();
    keep(&store, "a", &tone(100.0, 0.5, 4.0));
    let mut project = project(vec![clip("a", 0.0, 0.0, 4.0)]);
    let live = Arc::new(Live::new(project.clone(), store));
    let mut mixer = Mixer::new(live.clone(), 0.0, None);
    let mut heard = Vec::new();
    for step in 0..150 {
        if step == 40 {
            project.tracks[0].volume = 0.5;
            live.set(project.clone());
        }
        if step == 80 {
            project.tracks[0].clips[0].from = 0.0025;
            live.set(project.clone());
        }
        heard.extend_from_slice(mixer.advance().unwrap());
    }
    assert!((rms(&heard[5000..15_000]) - 0.3535).abs() < 0.01);
    assert!((rms(&heard[25_000..35_000]) - 0.1767).abs() < 0.01);
    let jump = heard.windows(2).map(|w| (w[1][0] - w[0][0]).abs());
    assert!(jump.fold(0.0, f32::max) < 0.03);
}

#[test]
fn loops_go_around() {
    let folder = Folder::new("loop");
    let store = folder.store();
    keep(&store, "a", &tone(100.0, 0.5, 4.0));
    let live = Arc::new(Live::new(project(vec![clip("a", 0.0, 0.0, 4.0)]), store));
    let region = Region {
        from: 1.0,
        to: 1.5,
        looped: true,
    };
    let mut mixer = Mixer::new(live, 1.0, Some(region));
    let mut out = Vec::new();
    while out.len() < RATE * 6 {
        assert!(mixer.next(&mut out));
    }
    assert!((mixer.moment(1.2) - 1.2).abs() < 1e-5);
    assert!((mixer.moment(2.7) - 1.2).abs() < 1e-5);
}

#[test]
fn echoes_ring_out_and_then_it_ends() {
    let folder = Folder::new("tail");
    keep(&folder.store(), "a", &tone(500.0, 0.5, 0.5));
    let mut project = project(vec![clip("a", 0.0, 0.0, 0.5)]);
    let dry = run(project.clone(), folder.store(), None).len() as f32 / RATE as f32;
    assert!((0.5..0.85).contains(&dry), "{dry}");
    project.tracks[0].effects = vec![EffectConfig {
        kind: "reverb".into(),
        enabled: true,
        params: [("decay".to_owned(), 3.0), ("mix".to_owned(), 50.0)].into(),
    }];
    let wet = run(project, folder.store(), None).len() as f32 / RATE as f32;
    assert!((1.2..5.0).contains(&wet), "{wet}");
}

#[test]
fn exports_can_be_played() {
    let folder = Folder::new("export");
    let store = folder.store();
    keep(&store, "a", &tone(440.0, 0.5, 2.0));
    let live = Arc::new(Live::new(project(vec![clip("a", 0.0, 0.0, 2.0)]), store));
    for name in ["out.wav", "out.mp3"] {
        let path = folder.0.join(name);
        export(live.clone(), None, &path, Format::of(&path)).unwrap();
        let audio = decode_all(&path, 60.0).unwrap();
        let audio = audio.as_chunks::<2>().0;
        let seconds = audio.len() as f32 / RATE as f32;
        assert!((1.99..2.5).contains(&seconds), "{name}: {seconds} s");
        let level = rms(&audio[RATE / 2..RATE]);
        assert!((level - 0.3535).abs() < 0.02, "{name}: {level}");
    }
    let size = |name: &str| fs::metadata(folder.0.join(name)).unwrap().len();
    assert!(size("out.mp3") * 5 < size("out.wav"));
}

#[test]
fn steady_noise_goes_and_the_rest_stays() {
    let folder = Folder::new("noise");
    let store = folder.store();
    let mut audio = noise(0.03, 3.0);
    let voice = tone(600.0, 0.3, 1.0);
    for (frame, voice) in audio[RATE..].iter_mut().zip(&voice) {
        *frame = [frame[0] + voice[0], frame[1] + voice[1]];
    }
    let pcm = keep(&store, "a", &audio);
    let whole = Stretch { from: 0.0, to: 3.0 };
    let only_noise = Stretch { from: 0.1, to: 0.9 };
    for (name, sample) in [("b", Some(only_noise)), ("c", None)] {
        let clean = store
            .write(name, |out| {
                tools::reduce_noise(&pcm, whole, sample, 1.0, out)
            })
            .unwrap();
        let clean = all(&clean);
        assert_eq!(clean.len(), audio.len());
        let quieter = rms(&clean[10_000..40_000]) / rms(&audio[10_000..40_000]);
        assert!(quieter < 0.12, "{name}: noise at {quieter}");
        let voice = rms(&clean[RATE + 10_000..2 * RATE - 10_000]);
        assert!((voice - 0.212).abs() < 0.03, "{name}: tone at {voice}");
    }
}

#[test]
fn the_middle_of_a_song_can_be_taken_out() {
    let folder = Folder::new("split");
    let store = folder.store();
    let singer = tone(700.0, 0.3, 2.0);
    let (left, right) = (tone(1900.0, 0.2, 2.0), tone(2900.0, 0.2, 2.0));
    let song: Vec<Frame> = (0..singer.len())
        .map(|i| [singer[i][0] + left[i][0], singer[i][1] + right[i][1]])
        .collect();
    let pcm = keep(&store, "a", &song);
    let whole = Stretch { from: 0.0, to: 2.0 };
    assert!(!tools::is_mono(&pcm, whole));
    let part = |name: &str, part| {
        let pcm = store.write(name, |out| tools::split_voice(&pcm, whole, part, 0.5, out));
        rms(&all(&pcm.unwrap())[20_000..70_000])
    };
    let (voice, music) = (part("v", Part::Voice), part("m", Part::Music));
    assert!((voice - 0.212).abs() < 0.03, "voice {voice}");
    assert!((music - 0.1414).abs() < 0.03, "music {music}");
    assert!(tools::is_mono(&keep(&store, "s", &singer), whole));
}

#[test]
fn pauses_are_found() {
    let folder = Folder::new("pauses");
    let store = folder.store();
    let mut audio = tone(300.0, 0.4, 1.0);
    audio.extend(noise(0.001, 1.0));
    audio.extend(tone(300.0, 0.4, 0.5));
    audio.extend(noise(0.001, 0.2));
    audio.extend(tone(300.0, 0.4, 0.5));
    let pcm = keep(&store, "a", &audio);
    let found = tools::silences(&pcm, Stretch { from: 0.0, to: 3.2 }, 35.0, 0.3);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!((found[0].0 - 1.06).abs() < 0.03 && (found[0].1 - 1.94).abs() < 0.03);
}

#[test]
fn voices_are_kept_at_their_place() {
    let folder = Folder::new("voice");
    let store = folder.store();
    let pcm = keep(&store, "a", &noise(0.02, 2.0));
    let whole = Stretch { from: 0.0, to: 2.0 };
    let mode = yapdeck_engine::NoiseMode::Balanced;
    let clean = store
        .write("b", |out| tools::keep_voice(&pcm, whole, mode, 1.0, out))
        .unwrap();
    assert_eq!(clean.frames(), pcm.frames());
    // From the first moment on.
    let levels = [&all(&clean)[..RATE], &all(&clean)[RATE..]].map(rms);
    assert!(levels.iter().all(|level| *level < 0.004), "{levels:?}");
}
