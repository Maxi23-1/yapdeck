//! Mixes real songs without a sound card, to look at the result.
//!
//! `cargo run --release -p yapdeck-dj --example mix -- SONGS SHEETS SCRIPT OUT`
//!
//! SONGS is a folder with decoded songs, SHEETS one with what is known about them, and SCRIPT a JSON
//! list: a number is that many seconds of music, `{"load": [0, "id"]}` puts a song on a deck,
//! `{"look": [0, "nightcore"]}` a look, and everything else is an action. OUT gets the sound as
//! 32-bit stereo, and OUT.log how everything stood ten times a second.

use serde_json::Value;
use std::{
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use yapdeck_beat::Song;
use yapdeck_dj::{Action, Look, Rig, Track, BLOCK};
use yapdeck_studio::Store;

/// Blocks that take longer than this are mentioned.
const SLOW: Duration = Duration::from_millis(3);

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn load(store: &Store, sheets: &Path, id: &str) -> Result<Arc<Track>> {
    let song: Song = serde_json::from_slice(&fs::read(sheets.join(format!("{id}.json")))?)?;
    let pcm = store.get(id).ok_or("the song is not there")?;
    let track = Track::from_song(id.into(), id.into(), pcm, &song);
    if let Some(parts) = store.parts(id) {
        let _ = track.stems.set(parts);
    }
    let begin = Instant::now();
    track.warm();
    println!("{id}: listened in {:.2} s", begin.elapsed().as_secs_f32());
    Ok(Arc::new(track))
}

fn second(blocks: usize) -> f64 {
    (blocks * BLOCK) as f64 / 48_000.0
}

fn main() -> Result<()> {
    yapdeck_dsp::prepare_thread();
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [songs, sheets, script, out] = &args[..] else {
        return Err("SONGS SHEETS SCRIPT OUT".into());
    };
    let store = Store::new(songs.clone())?;
    let steps: Vec<Value> = serde_json::from_slice(&fs::read(script)?)?;
    let mut sound = std::io::BufWriter::new(fs::File::create(out)?);
    let mut log = std::io::BufWriter::new(fs::File::create(out.with_extension("log"))?);
    let mut rig = Rig::new();
    let (mut main, mut ears) = ([[0.0; 2]; BLOCK], [[0.0; 2]; BLOCK]);
    let mut blocks = 0usize;
    let (mut longest, mut all) = (Duration::ZERO, Duration::ZERO);
    for step in steps {
        if let Some(seconds) = step.as_f64() {
            for _ in 0..(seconds * 48_000.0) as usize / BLOCK {
                let begin = Instant::now();
                rig.render(&mut main, &mut ears);
                let took = begin.elapsed();
                all += took;
                longest = longest.max(took);
                if took > SLOW {
                    println!(
                        "{:.2} s: {:.1} ms",
                        second(blocks),
                        took.as_secs_f64() * 1000.0
                    );
                }
                blocks += 1;
                for sample in main.as_flattened() {
                    sound.write_all(&sample.to_le_bytes())?;
                }
                if blocks.is_multiple_of(37) {
                    let state = serde_json::to_string(&rig.state())?;
                    writeln!(log, "{:.3} {state}", second(blocks))?;
                }
            }
        } else if let Some([deck, id]) = step["load"].as_array().map(Vec::as_slice) {
            let track = load(&store, sheets, id.as_str().unwrap_or_default())?;
            rig.load(deck.as_u64().unwrap_or(0) as usize, track);
        } else if let Some([deck, look]) = step["look"].as_array().map(Vec::as_slice) {
            let look = look.as_str().and_then(Look::preset).map(Box::new);
            rig.wear(deck.as_u64().unwrap_or(0) as usize, look);
        } else {
            rig.act(serde_json::from_value::<Action>(step)?);
        }
        drop(rig.waste().collect::<Vec<_>>());
    }
    let seconds = second(blocks);
    println!(
        "{seconds:.0} s, {:.1} % of a core, longest block {:.2} ms of {:.2}",
        all.as_secs_f64() / seconds * 100.0,
        longest.as_secs_f64() * 1000.0,
        BLOCK as f64 / 48.0
    );
    Ok(())
}
