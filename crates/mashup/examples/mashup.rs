//! Makes a mashup of songs that `songs` got ready, without the app.
//!
//! `mashup FOLDER a b [c d] --out FOLDER [--name NAME] [--wish JSON] [--fresh] [--keep] [--mp3]`
//!
//! The wish is as the app has it, only that ' may be written instead of ", such as
//! `{'preset':'duel','seed':3}`.
//!
//! What was found out about a song is kept in its folder, unless it is to be found out `--fresh`.
//! With `--plans 10` only the plans of ten versions are made.
//! With `--costs` every lane is also made on its own, to see how long it takes. With `--keep` the recordings of all lanes stay, to be looked at.

use std::{collections::HashMap, error::Error, fs, path::Path, path::PathBuf, time::Instant};
use yapdeck_mashup::{plan, render, Lane, Plan, Source, Wish};
use yapdeck_studio::Store;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn load(store: &Store, folder: &Path, name: &str, fresh: bool) -> Result<Source> {
    let song = serde_json::from_slice(&fs::read(folder.join(format!("{name}.json")))?)?;
    let pcm = store.get(name).ok_or("not decoded")?;
    let source = Source::new(name.into(), name.into(), song, pcm, store.parts(name));
    let known = folder.join(format!("{name}.{}.known", yapdeck_mashup::DETAILS));
    if !fresh && known.exists() {
        return Ok(source.with_details(serde_json::from_slice(&fs::read(known)?)?));
    }
    let details = source.study(&|_| true).ok_or("not studied")?;
    fs::write(known, serde_json::to_vec(details)?)?;
    Ok(source)
}

/// Seconds that every lane takes when it is made on its own, on top of an empty mashup.
fn costs(sources: &[Source], plan: &Plan, store: &Store) -> Result<()> {
    let time = |name: &str, lanes: Vec<Lane>| -> Result<f32> {
        let part = Plan {
            lanes,
            effects: Vec::new(),
            pump: Vec::new(),
            ..plan.clone()
        };
        let begin = Instant::now();
        render(sources, &part, store, name, |_| true)?;
        Ok(begin.elapsed().as_secs_f32())
    };
    let empty = time("empty", Vec::new())?;
    println!("cost empty {empty:.2} of {:.0}", plan.duration);
    let pulse = plan.pulse();
    for (n, lane) in plan.lanes.iter().enumerate() {
        let long =
            |clip: &yapdeck_mashup::Clip| pulse.time(clip.at + clip.beats) - pulse.time(clip.at);
        let seconds: f64 = lane.clips.iter().map(long).sum();
        println!(
            "cost {:?} of {} lead {} speed {:.3} pitch {:.2} clips {} seconds {seconds:.1} took {:.2}",
            lane.stem,
            lane.song,
            lane.lead,
            plan.songs[lane.song].speed,
            plan.songs[lane.song].pitch,
            lane.clips.len(),
            time(&format!("cost-{n}"), vec![lane.clone()])? - empty
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut places: Vec<String> = Vec::new();
    let mut options: HashMap<String, String> = HashMap::new();
    let mut words = std::env::args().skip(1).peekable();
    while let Some(word) = words.next() {
        match word.strip_prefix("--") {
            Some(name) => {
                let value = words.next_if(|next| !next.starts_with("--"));
                options.insert(name.into(), value.unwrap_or_default());
            }
            None => places.push(word),
        }
    }
    let folder = PathBuf::from(places.first().ok_or("which folder?")?);
    let out = PathBuf::from(options.get("out").map_or(".", String::as_str));
    fs::create_dir_all(&out)?;
    let name = options.get("name").map_or("mashup", String::as_str);

    let songs = Store::new(folder.clone())?;
    let begin = Instant::now();
    let sources = places[1..]
        .iter()
        .map(|name| load(&songs, &folder, name, options.contains_key("fresh")))
        .collect::<Result<Vec<_>>>()?;
    let studied = begin.elapsed().as_secs_f32();

    let wish: Wish = match options.get("wish") {
        Some(text) => serde_json::from_str(&text.replace('\'', "\""))?,
        None => Wish::default(),
    };
    // Only the plans of many versions, to see what they have in common.
    if let Some(count) = options.get("plans") {
        for seed in 1..=count.parse::<u64>()? {
            let begin = Instant::now();
            let made = plan(
                &sources,
                &Wish {
                    seed,
                    ..wish.clone()
                },
                |_| true,
            )?;
            println!("{name} {seed}: {:.1} s", begin.elapsed().as_secs_f32());
            fs::write(
                out.join(format!("{name}-{seed}.json")),
                serde_json::to_vec(&serde_json::json!({ "plan": made }))?,
            )?;
        }
        return Ok(());
    }
    let begin = Instant::now();
    let plan = plan(&sources, &wish, |_| true)?;
    let planned = begin.elapsed().as_secs_f32();

    let work = out.join(format!("{name}.lanes"));
    let _ = fs::remove_dir_all(&work);
    let store = Store::new(work.clone())?;
    if options.contains_key("costs") {
        costs(&sources, &plan, &store)?;
    }
    let begin = Instant::now();
    let mut told: Vec<(f32, f32)> = Vec::new();
    let rendered = render(&sources, &plan, &store, "mix", |done| {
        told.push((begin.elapsed().as_secs_f32(), done));
        true
    })?;
    // How far the progress was from the time that had really passed, at worst.
    let whole = begin.elapsed().as_secs_f32();
    let off = told
        .iter()
        .map(|(time, done)| time / whole - done)
        .fold(
            0.0f32,
            |most, off| if off.abs() > most.abs() { off } else { most },
        );
    let asked = told.windows(2).map(|pair| pair[1].0 - pair[0].0);
    println!(
        "progress is off by {off:+.2} at most, longest silence {:.2} s",
        asked.fold(0.0, f32::max)
    );
    println!(
        "{name}: studied {studied:.1} s, planned {planned:.1} s, rendered {:.1} s, {:.1} LUFS, {:.2} dBTP, limiter {:.1} dB",
        begin.elapsed().as_secs_f32(),
        rendered.loudness,
        rendered.peak,
        rendered.limited
    );
    let about = serde_json::json!({
        "plan": plan, "tracks": rendered.tracks.iter().map(|track| &track.moves).collect::<Vec<_>>(), "gain": rendered.gain, "moves": rendered.moves,
        "loudness": rendered.loudness, "peak": rendered.peak, "limited": rendered.limited, "progress": told, "seconds": whole,
    });
    fs::write(
        out.join(format!("{name}.json")),
        serde_json::to_vec(&about)?,
    )?;
    if options.contains_key("mp3") {
        yapdeck_studio::save(&rendered.mix, &out.join(format!("{name}.mp3")))?;
    }
    drop((rendered, store));
    if !options.contains_key("keep") {
        fs::remove_dir_all(work)?;
    }
    Ok(())
}
