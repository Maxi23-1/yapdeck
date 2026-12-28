//! With the real network. Needs the unpacked download:
//!
//! `YAPDECK_STEMS=<folder> cargo test -p yapdeck-stems --test song -- --ignored --nocapture`
//!
//! With `YAPDECK_STEMS_SONG=<file>`, 48 kHz stereo as raw `f32`, it also takes that apart, on the
//! graphics card or with `YAPDECK_STEMS_CPU=1` on the processor, and writes `<file>.<part>`.

use std::{
    cell::{Cell, RefCell},
    env, fs,
    io::Write,
    path::PathBuf,
    time::Instant,
};
use yapdeck_stems::{check, Device, Frame, Splitter, PARTS};

fn folder() -> PathBuf {
    env::var_os("YAPDECK_STEMS")
        .expect("YAPDECK_STEMS is the folder of the download")
        .into()
}

#[test]
#[ignore]
fn the_download_works() {
    check(&folder()).unwrap();
    assert!(check(&folder().join("missing")).is_err());
}

#[test]
#[ignore]
fn both_devices_agree() {
    let song: Vec<Frame> = (0..48_000 * 14)
        .map(|n| {
            let seconds = n as f32 / 48_000.0;
            let wave = |hz: f32| (seconds * hz * std::f32::consts::TAU).sin();
            let beat = (-(seconds * 2.0).fract() * 12.0).exp();
            let left = wave(55.0) * 0.2 + wave(60.0) * beat * 0.5;
            [left + wave(440.0) * 0.1, left + wave(554.4) * 0.1]
        })
        .collect();
    let split = |device| {
        let mut splitter = Splitter::open(&folder(), device).unwrap();
        println!("{device:?} uses the graphics card: {}", splitter.uses_gpu());
        let mut parts: [Vec<Frame>; PARTS] = Default::default();
        let read = |from: i64, buffer: &mut [Frame]| {
            buffer.copy_from_slice(&song[from as usize..][..buffer.len()]);
        };
        let write = |pieces: [&[Frame]; PARTS]| {
            for (part, piece) in parts.iter_mut().zip(pieces) {
                part.extend_from_slice(piece);
            }
            Ok(())
        };
        let done = splitter.split(song.len() as i64, read, write, |_| true);
        assert!(done.unwrap());
        parts
    };
    let (first, second) = (split(Device::Auto), split(Device::Cpu));
    for (first, second) in first.iter().zip(&second) {
        let pairs = first.iter().flatten().zip(second.iter().flatten());
        let largest = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(largest < 0.01, "{largest}");
    }
}

#[test]
#[ignore]
fn takes_a_song_apart() {
    let Some(file) = env::var_os("YAPDECK_STEMS_SONG").map(PathBuf::from) else {
        return;
    };
    let bytes = fs::read(&file).unwrap();
    let numbers = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|x| f32::from_le_bytes(*x));
    let numbers: Vec<f32> = numbers.collect();
    let song = numbers.as_chunks::<2>().0;
    let device = match env::var_os("YAPDECK_STEMS_CPU") {
        Some(_) => Device::Cpu,
        None => Device::Auto,
    };
    let start = Instant::now();
    let mut splitter = Splitter::open(&folder(), device).unwrap();
    println!(
        "opened in {:.1?}, graphics card: {}",
        start.elapsed(),
        splitter.uses_gpu()
    );

    let names = ["voice", "drums", "bass", "rest"];
    let mut files = names.map(|name| fs::File::create(file.with_extension(name)).unwrap());
    let written = Cell::new(0);
    let largest = Cell::new(0.0_f32);
    let read = |from: i64, buffer: &mut [Frame]| {
        buffer.copy_from_slice(&song[from as usize..][..buffer.len()]);
    };
    let write = |pieces: [&[Frame]; PARTS]| {
        for (n, song) in song[written.get()..][..pieces[0].len()].iter().enumerate() {
            for side in 0..2 {
                let sum: f32 = pieces.iter().map(|piece| piece[n][side]).sum();
                largest.set(largest.get().max((sum - song[side]).abs()));
            }
        }
        written.set(written.get() + pieces[0].len());
        for (file, piece) in files.iter_mut().zip(pieces) {
            let bytes: Vec<u8> = piece
                .iter()
                .flatten()
                .flat_map(|x| x.to_le_bytes())
                .collect();
            file.write_all(&bytes)?;
        }
        Ok(())
    };
    let start = Instant::now();
    let times = RefCell::new(Vec::new());
    let progress = |_| {
        times.borrow_mut().push(start.elapsed().as_secs_f32());
        true
    };
    assert!(splitter
        .split(song.len() as i64, read, write, progress)
        .unwrap());
    let seconds = start.elapsed().as_secs_f32();
    let pieces: Vec<f32> = times.borrow().windows(2).map(|w| w[1] - w[0]).collect();
    println!(
        "{seconds:.1} s, graphics card at the end: {}",
        splitter.uses_gpu()
    );
    println!("each piece: {pieces:.2?}");
    println!("the sum is off by at most {:e}", largest.get());
    assert_eq!(written.get(), song.len());
    assert!(largest.get() < 1e-6);
}
