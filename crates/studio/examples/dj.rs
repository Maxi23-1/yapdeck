//! Mixes songs into each other, or puts a drop into one, without the app.
//!
//! `dj FOLDER mix STYLE BEATS a.mp3 b.mp3 ...` or `dj FOLDER drop KIND BEATS a.mp3 [SECONDS]`
//!
//! The result, and what was heard of it, goes into the folder. `all` tries every style or kind.

use std::{error::Error, fs, path::Path, sync::Arc, time::Instant};
use yapdeck_beat::Song;
use yapdeck_studio::{
    dj::{self, Drop, Extra, Join, Kind, Names, Songs, Style},
    export, Clip, Format, Live, Media, Project, Region, Store, Track,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn written<T: std::fmt::Debug>(value: &T) -> String {
    format!("{value:?}").to_lowercase()
}

fn keep(
    store: &Arc<Store>,
    project: &Project,
    extras: &[Extra],
    stretch: (f64, f64),
    path: &Path,
) -> Result<()> {
    for extra in extras {
        extra.make(store)?;
    }
    for clip in project.tracks.iter().flat_map(|track| &track.clips) {
        store.make_variant(&clip.media, clip.speed, clip.pitch)?;
    }
    let live = Arc::new(Live::new(project.clone(), store.clone()));
    let region = Region {
        from: stretch.0.max(0.0),
        to: stretch.1,
        looped: false,
    };
    export(live, Some(region), path, Format::Wav)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, what, way, beats, files @ ..] = &args[..] else {
        return Err("see the top of the example".into());
    };
    let folder = Path::new(folder);
    let store = Arc::new(Store::new(folder.join("decoded"))?);
    let beats: f64 = beats.parse()?;
    let (mut songs, mut project) = (Songs::new(), Project::default());
    let mut clips: Vec<Clip> = Vec::new();
    let mut at = None;
    for file in files {
        if let Ok(seconds) = file.parse::<f64>() {
            at = Some(seconds);
            continue;
        }
        let path = Path::new(file);
        let id = path.file_stem().and_then(|x| x.to_str()).ok_or("name")?;
        let pcm = match store.get(id) {
            Some(pcm) => pcm,
            None => store.decode(id, path, 1200.0, |_| ())?,
        };
        let clock = Instant::now();
        let song: Song = yapdeck_beat::analyse(pcm.frames(), |at, out| pcm.read(at, out));
        println!(
            "{id}: {:.2} bpm, sure {:.2}, {:.1} LUFS, heard in {:.1} s",
            song.bpm,
            song.sure,
            song.loudness,
            clock.elapsed().as_secs_f32()
        );
        for section in &song.sections {
            println!(
                "  {:6.1} to {:6.1}  {:.2}  {:?}",
                section.from, section.to, section.energy, section.label
            );
        }
        let start = clips.last().map_or(0.0, Clip::end);
        clips.push(Clip {
            id: format!("clip-{}", clips.len()),
            media: id.into(),
            start,
            length: pcm.duration(),
            ..Clip::default()
        });
        project.media.push(Media {
            id: id.into(),
            duration: pcm.duration(),
            ..Media::default()
        });
        songs.insert(id.into(), Arc::new(song));
    }
    let row: Vec<String> = clips.iter().map(|clip| clip.id.clone()).collect();
    project.tracks.push(Track {
        clips,
        ..Track::default()
    });
    let mut count = 0;
    let mut new_id = || {
        count += 1;
        format!("made-{count}")
    };
    let wants = |name: String| way == "all" || way == "auto" || *way == name;
    if what == "mix" {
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
        for style in styles.into_iter().filter(|style| wants(written(style))) {
            let join = Join {
                style: (way != "auto").then_some(style),
                beats: (beats > 0.0).then_some(beats),
                ..Join::default()
            };
            let joins = vec![join; row.len()];
            let clock = Instant::now();
            let mixed = dj::mix(&project, &songs, &row, &joins, &Names::new(), &mut new_id)?;
            let planned = clock.elapsed().as_secs_f32();
            for (n, join) in mixed.joins.iter().enumerate() {
                println!("{join:?}");
                let path = folder.join(format!("mix-{}-{n}.wav", written(&join.style)));
                let stretch = (join.from - 6.0, join.to + 12.0);
                keep(&store, &mixed.project, &mixed.extras, stretch, &path)?;
            }
            println!(
                "planned in {planned:.4} s, made in {:.1} s",
                clock.elapsed().as_secs_f32()
            );
            fs::write(folder.join("mix.txt"), format!("{:#?}", mixed.project))?;
            if way == "auto" {
                break;
            }
        }
        return Ok(());
    }
    let moments = dj::moments(&project, &songs);
    println!("{moments:#?}");
    let best = moments.iter().max_by(|a, b| a.score.total_cmp(&b.score));
    let at = at.or(best.map(|best| best.at)).ok_or("no good moment")?;
    let kinds = [
        Kind::Riser,
        Kind::Snare,
        Kind::Stutter,
        Kind::Tape,
        Kind::Double,
    ];
    for kind in kinds.into_iter().filter(|kind| wants(written(kind))) {
        let wish = Drop {
            at,
            kind,
            beats,
            clips: Vec::new(),
            jump: false,
        };
        let done = dj::drop(&project, &songs, &wish, &Names::new(), &mut new_id)?;
        println!(
            "{kind:?}: {:.2} {:.2} {:.2} {:?}",
            done.from, done.at, done.until, done.notes
        );
        let path = folder.join(format!("drop-{}.wav", written(&kind)));
        let stretch = (done.from - 4.0, done.until + 4.0);
        keep(&store, &done.project, &done.extras, stretch, &path)?;
    }
    Ok(())
}
