//! Recording your own voice, with effects, into a draft.

use crate::{
    app::App,
    audio,
    error::{AppError, Result},
    files::Arrival,
    util::{lock, new_id},
};
use cpal::traits::{DeviceTrait, HostTrait};
use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::PathBuf,
    str::FromStr,
    sync::mpsc::Receiver,
    thread::JoinHandle,
};
use yapdeck_engine::RATE;

pub struct Recording {
    path: PathBuf,
    /// Ends with the number of samples written.
    writer: JoinHandle<std::io::Result<u32>>,
}

impl App {
    pub fn start_recording(&self) -> Result<()> {
        let mut recording = lock(&self.recording);
        if recording.is_some() {
            return Ok(());
        }
        if !has_microphone(self.settings().input.as_deref()) {
            return Err(AppError::new("noMic", "there is no microphone"));
        }
        let path = self
            .paths
            .cache()
            .join(format!("recording-{}.wav", new_id()));
        let file = BufWriter::new(File::create(&path)?);
        let voice = self.engine.record_voice();
        *recording = Some(Recording {
            path,
            writer: std::thread::spawn(move || write_mono(file, RATE, voice)),
        });
        Ok(())
    }

    /// Slow: measures the recording.
    pub fn stop_recording(&self) -> Result<Arrival> {
        let recording = lock(&self.recording).take();
        let recording = recording.ok_or_else(AppError::not_found)?;
        self.engine.stop_recording();
        let written = recording.writer.join();
        let count = written.map_err(|_| AppError::other("the recording was interrupted"))??;
        let silent = || AppError::new("micSilent", "the microphone sent nothing");
        if count == 0 {
            return Err(silent());
        }
        let analysis = audio::examine(&recording.path)?;
        // One that is muted, or that the system keeps from us, sends nothing but zeros.
        if analysis.peak == 0.0 {
            return Err(silent());
        }
        Ok(Arrival {
            analysis,
            path: recording.path,
            keep_file: false,
            title: String::new(),
            source: None,
        })
    }
}

fn has_microphone(id: Option<&str>) -> bool {
    let host = cpal::default_host();
    let device = match id {
        Some(id) => cpal::DeviceId::from_str(id)
            .ok()
            .and_then(|id| host.device_by_id(&id)),
        None => host.default_input_device(),
    };
    device.is_some_and(|device| device.default_input_config().is_ok())
}

/// Writes 16-bit mono until the sender is dropped or the longest allowed sound is full.
fn write_mono<W: Write + Seek>(
    mut file: W,
    rate: u32,
    voice: Receiver<Vec<f32>>,
) -> std::io::Result<u32> {
    let most = (audio::LONGEST * rate as f32) as u32;
    let mut count = 0u32;
    file.write_all(&header(rate, 0))?;
    for block in voice {
        let room = (most - count) as usize;
        for sample in block.iter().take(room) {
            file.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
        }
        count += block.len().min(room) as u32;
        if count == most {
            break;
        }
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header(rate, count * 2))?;
    file.flush()?;
    Ok(count)
}

fn header(rate: u32, bytes: u32) -> Vec<u8> {
    let mut header = Vec::with_capacity(44);
    header.extend(b"RIFF");
    header.extend((36 + bytes).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16u32.to_le_bytes());
    for value in [1u16, 1] {
        header.extend(value.to_le_bytes());
    }
    header.extend(rate.to_le_bytes());
    header.extend((rate * 2).to_le_bytes());
    for value in [2u16, 16] {
        header.extend(value.to_le_bytes());
    }
    header.extend(b"data");
    header.extend(bytes.to_le_bytes());
    header
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, sync::mpsc::channel};

    #[test]
    fn writes_a_complete_wav() {
        let (tx, rx) = channel();
        tx.send(vec![0.0, 1.0]).unwrap();
        tx.send(vec![-1.0]).unwrap();
        drop(tx);
        let mut file = Cursor::new(Vec::new());
        assert_eq!(write_mono(&mut file, 16_000, rx).unwrap(), 3);
        let bytes = file.into_inner();
        assert_eq!(bytes.len(), 44 + 6);
        assert_eq!(&bytes[..44], header(16_000, 6));
        assert_eq!(bytes[44..], [0, 0, 0xFF, 0x7F, 0x01, 0x80]);
    }
}
