//! Gets songs ready for the other example: decodes them, listens to them and takes them apart.
//!
//! `songs FOLDER STEMS a.mp3 b.m4a ...` leaves `a.pcm`, `a.split` and `a.json` in the folder, as the
//! app does. STEMS is the folder with the splitter that the app downloads.

use std::{error::Error, fs, path::PathBuf, time::Instant};
use yapdeck_stems::{Device, Splitter};
use yapdeck_studio::Store;

fn main() -> Result<(), Box<dyn Error>> {
    let mut words = std::env::args().skip(1).map(PathBuf::from);
    let (Some(folder), Some(stems)) = (words.next(), words.next()) else {
        return Err("songs FOLDER STEMS files...".into());
    };
    let store = Store::new(folder.clone())?;
    let mut splitter = None;
    for file in words {
        let name = file.file_stem().and_then(|x| x.to_str()).unwrap_or("song");
        let clock = Instant::now();
        let pcm = match store.get(name) {
            Some(pcm) => pcm,
            None => store.decode(name, &file, 1200.0, |_| ())?,
        };
        let known = folder.join(format!("{name}.json"));
        if !known.exists() {
            let song = yapdeck_beat::analyse(pcm.frames(), |from, out| pcm.read(from, out));
            fs::write(&known, serde_json::to_vec(&song)?)?;
            println!(
                "{name}: {:.2} bpm, sure {:.2}, {:?}",
                song.bpm, song.sure, song.key
            );
        }
        if store.parts(name).is_none() {
            let splitter = match &mut splitter {
                Some(splitter) => splitter,
                None => splitter.insert(
                    Splitter::open(&stems, Device::Gpu)
                        .or_else(|_| Splitter::open(&stems, Device::Cpu))?,
                ),
            };
            store.write_parts(name, |writer| {
                splitter
                    .split(
                        pcm.frames(),
                        |from, out| pcm.read(from, out),
                        |parts| writer.push(parts),
                        |_| true,
                    )
                    .map_err(std::io::Error::other)
            })?;
        }
        println!("{name}: {:.0} s", clock.elapsed().as_secs_f32());
    }
    Ok(())
}
