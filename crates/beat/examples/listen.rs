//! Prints what is found in music files, one line of JSON for each. Needs ffmpeg in the path.
//! With `@list.txt` instead of a file, the files are the lines of that list.

use std::{io::Read, process::Command, process::Stdio, time::Instant};
use yapdeck_beat::{analyse, detail, Frame};

fn decode(path: &str) -> std::io::Result<Vec<Frame>> {
    let mut child = Command::new("ffmpeg")
        .args([
            "-v", "error", "-i", path, "-f", "f32le", "-ac", "2", "-ar", "48000", "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        out.read_to_end(&mut bytes)?;
    }
    child.wait()?;
    let sample = |bytes: &[u8]| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    Ok(bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|frame| [sample(&frame[..4]), sample(&frame[4..])])
        .collect())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut files = Vec::new();
    for name in std::env::args().skip(1) {
        match name.strip_prefix('@') {
            Some(list) => files.extend(std::fs::read_to_string(list)?.lines().map(String::from)),
            None => files.push(name),
        }
    }
    for file in files {
        let song = decode(&file)?;
        let read = |from: i64, out: &mut [Frame]| {
            for (n, frame) in out.iter_mut().enumerate() {
                let at = usize::try_from(from + n as i64).ok();
                *frame = at.and_then(|at| song.get(at)).copied().unwrap_or_default();
            }
        };
        let clock = Instant::now();
        let found = analyse(song.len() as i64, read);
        let took = clock.elapsed().as_secs_f32();
        let beats = detail(&found, song.len() as i64, read).beats.len();
        let line =
            serde_json::json!({ "file": file, "took": took, "details": beats, "song": found });
        println!("{line}");
    }
    Ok(())
}
