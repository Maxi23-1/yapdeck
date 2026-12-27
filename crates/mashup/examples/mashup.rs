//! Makes a mashup of two songs without the app.
//!
//! `cargo run -p yapdeck-mashup --example mashup -- a.wav b.wav --stems DIR_A DIR_B --out FOLDER`
//! `[--name NAME] [--seed 1] [--chaos 0.5] [--first 0|1] [--seconds N] [--avoid 1,2] [--loud]`
//! `[--lanes] [--cache FOLDER]`
//!
//! A folder with stems holds `voice`, `drums`, `bass` (or files that end like that, `vocals` too)
//! as WAV or FLAC. A cache keeps what was decoded and found out, for the next time.

use std::{
    collections::HashMap,
    error::Error,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
use yapdeck_mashup::{plan, render, Source, Stem, Wish};
use yapdeck_studio::{AudioFile, Format, Pcm, Store};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn find(folder: &Path, names: &[&str]) -> Result<PathBuf> {
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        let stem = path
            .file_stem()
            .and_then(|x| x.to_str())
            .unwrap_or_default();
        if names.iter().any(|name| stem.ends_with(name)) {
            return Ok(path);
        }
    }
    Err(format!("no {} in {}", names[0], folder.display()).into())
}

fn load(store: &Store, file: &Path, stems: Option<&Path>, cache: Option<&Path>) -> Result<Source> {
    let name = file
        .file_stem()
        .and_then(|x| x.to_str())
        .unwrap_or("song")
        .to_owned();
    let decode = |name: &str, file: &Path| match store.get(name) {
        Some(known) => Ok(known),
        None => store.decode(name, file, 1200.0, |_| ()),
    };
    let pcm = decode(&name, file)?;
    let parts = match stems {
        Some(folder) => {
            let part = |part: &str, names: &[&str]| -> Result<Arc<Pcm>> {
                Ok(decode(&format!("{name}-{part}"), &find(folder, names)?)?)
            };
            let voice = part("voice", &["voice", "vocals"])?;
            let drums = part("drums", &["drums"])?;
            let bass = part("bass", &["bass"])?;
            // The rest is what is left, so that all of it is the song again.
            let known = store.get(&format!("{name}-rest"));
            let rest = match known {
                Some(known) => known,
                None => store.write(&format!("{name}-rest"), |writer| {
                    let mut song = vec![[0.0; 2]; 48_000];
                    let mut other = song.clone();
                    for from in (0..pcm.frames()).step_by(48_000) {
                        pcm.read(from, &mut song);
                        for stem in [&voice, &drums, &bass] {
                            stem.read(from, &mut other);
                            for (left, x) in song.iter_mut().flatten().zip(other.iter().flatten()) {
                                *left -= x;
                            }
                        }
                        writer.push(&song[..song.len().min((pcm.frames() - from) as usize)])?;
                    }
                    Ok(())
                })?,
            };
            Some([voice, drums, bass, rest])
        }
        None => None,
    };
    let known = cache.map(|folder| folder.join(format!("{name}.song.json")));
    let song = match known.as_ref().filter(|file| file.exists()) {
        Some(file) => serde_json::from_slice(&fs::read(file)?)?,
        None => yapdeck_beat::analyse(pcm.frames(), |from, out| pcm.read(from, out)),
    };
    if let Some(file) = known {
        fs::write(file, serde_json::to_vec(&song)?)?;
    }
    println!(
        "{name}: {:.2} bpm, {} beats, sure {:.2}, key {:?}",
        song.bpm,
        song.beats.len(),
        song.sure,
        song.key
    );
    Ok(Source::new(name.clone(), name, song, pcm, parts))
}

/// Listens to the parts, unless the cache knows them.
fn study(source: Source, cache: Option<&Path>) -> Result<Source> {
    let kind = if source.stems.is_some() {
        "parts"
    } else {
        "whole"
    };
    let known = cache.map(|folder| folder.join(format!("{}.{kind}.json", source.id)));
    if let Some(file) = known.as_ref().filter(|file| file.exists()) {
        return Ok(source.with_details(serde_json::from_slice(&fs::read(file)?)?));
    }
    if let (Some(details), Some(file)) = (source.study(&|_| true), known) {
        fs::write(file, serde_json::to_vec(details)?)?;
    }
    Ok(source)
}

fn save(pcm: &Pcm, path: &Path) -> Result<()> {
    let mut file = AudioFile::create(path, Format::of(path))?;
    let mut block = vec![[0.0; 2]; 48_000];
    for from in (0..pcm.frames()).step_by(48_000) {
        pcm.read(from, &mut block);
        file.push(&block[..block.len().min((pcm.frames() - from) as usize)])?;
    }
    Ok(file.finish()?)
}

fn main() -> Result<()> {
    let mut songs: Vec<PathBuf> = Vec::new();
    let mut options: HashMap<String, Vec<String>> = HashMap::new();
    let mut open: Option<String> = None;
    for word in std::env::args().skip(1) {
        match (word.strip_prefix("--"), &open) {
            (Some(name), _) => {
                options.entry(name.into()).or_default();
                open = Some(name.into());
            }
            (None, Some(name)) => options.entry(name.clone()).or_default().push(word),
            (None, None) => songs.push(word.into()),
        }
    }
    let option = |name: &str| options.get(name).and_then(|x| x.first());
    let number = |name: &str| option(name).and_then(|x| x.parse::<f64>().ok());
    let out = PathBuf::from(option("out").map_or(".", String::as_str));
    fs::create_dir_all(&out)?;
    let work = out.join(format!("work-{}", std::process::id()));
    let store = Store::new(work.clone())?;

    let cache = option("cache").map(PathBuf::from);
    let songs_in = Store::new(cache.clone().unwrap_or_else(|| work.clone()))?;

    let begin = Instant::now();
    let stems = options.get("stems");
    let mut sources = Vec::new();
    for (n, song) in songs.iter().enumerate() {
        let folder = stems.and_then(|x| x.get(n)).map(PathBuf::from);
        sources.push(load(&songs_in, song, folder.as_deref(), cache.as_deref())?);
    }
    println!(
        "decoded and listened: {:.1} s",
        begin.elapsed().as_secs_f32()
    );
    let begin = Instant::now();
    let sources = sources
        .into_iter()
        .map(|source| study(source, cache.as_deref()))
        .collect::<Result<Vec<_>>>()?;
    println!("studied: {:.2} s", begin.elapsed().as_secs_f32());

    let wish = Wish {
        seed: number("seed").unwrap_or(1.0) as u64,
        chaos: number("chaos").unwrap_or(0.5) as f32,
        first_voice: number("first").map(|x| x as usize),
        seconds: number("seconds").map(|x| x as f32),
        loud: options.contains_key("loud"),
        avoid: option("avoid").map_or_else(Vec::new, |x| {
            x.split(',').filter_map(|x| x.parse().ok()).collect()
        }),
    };
    let begin = Instant::now();
    let plan = plan(&sources, &wish, |_| true)?;
    println!("planned: {:.2} s", begin.elapsed().as_secs_f32());
    println!(
        "{:.2} bpm, verdict {:.2}, {:?} {:?}",
        plan.bpm, plan.verdict, plan.reasons, plan.warnings
    );
    for song in &plan.songs {
        println!(
            "  {}: pitch {:+.2}, speed {:.3}, counted x{}",
            song.title, song.pitch, song.speed, song.times
        );
    }
    for section in &plan.sections {
        println!(
            "  {:6.1} {:6.1} {:?}: voice {:?}, drums {:?}, music {:?}, fit {:.2}, harmony {:.2}",
            section.from,
            section.to,
            section.kind,
            section.voice,
            section.drums,
            section.music,
            section.fit,
            section.harmony
        );
    }
    let begin = Instant::now();
    let rendered = render(&sources, &plan, &store, "mix", |_| true)?;
    println!(
        "rendered {:.0} s in {:.1} s: {:.1} LUFS, {:.2} dBTP, limiter {:.1} dB",
        plan.duration,
        begin.elapsed().as_secs_f32(),
        rendered.loudness,
        rendered.peak,
        rendered.limited
    );

    let name = option("name").cloned().unwrap_or_else(|| "mashup".into());
    save(&rendered.mix, &out.join(format!("{name}.wav")))?;
    fs::write(
        out.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&plan)?,
    )?;
    if options.contains_key("lanes") {
        for track in &rendered.tracks {
            let lane = track.lane.map(|n| &plan.lanes[n]);
            let lane = lane.map_or("fx".into(), |lane| {
                format!(
                    "{}-{:?}{}",
                    lane.song,
                    lane.stem,
                    if lane.lead { "-lead" } else { "" }
                )
            });
            save(&track.pcm, &out.join(format!("{name}.{lane}.wav")))?;
        }
    }
    if options.contains_key("lanes") {
        // The drums that belong to each voice, moved like the voice, show whether it is in time.
        let mut check = plan.clone();
        check.lanes.retain(|lane| lane.lead);
        for lane in &mut check.lanes {
            (lane.stem, lane.lead) = (Stem::Drums, false);
            lane.gain = vec![(0.0, 0.0)];
            lane.low_cut = vec![(0.0, 20.0)];
        }
        check.effects.clear();
        let rendered = render(&sources, &check, &store, "check", |_| true)?;
        for track in &rendered.tracks {
            let song = track.lane.map_or(0, |n| check.lanes[n].song);
            save(
                &track.pcm,
                &out.join(format!("{name}.{song}-Drums-check.wav")),
            )?;
        }
    }
    drop((rendered, sources));
    drop((store, songs_in));
    let _ = fs::remove_dir_all(work);
    Ok(())
}
