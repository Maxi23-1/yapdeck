//! Just enough WAV: 16-bit PCM and 32-bit float in, 16-bit PCM out.
#![allow(dead_code)]

use std::fs;
use std::io;
use std::path::Path;

pub struct Wav {
    pub sample_rate: u32,
    pub channels: usize,
    /// Interleaved.
    pub samples: Vec<f32>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Wav> {
    let data = fs::read(path)?;
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(invalid("not a WAV file"));
    }
    let u16_at = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
    let u32_at =
        |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    let mut at = 12;
    let mut format = None;
    while at + 8 <= data.len() {
        let size = u32_at(at + 4) as usize;
        let body = at + 8;
        let end = (body + size).min(data.len());
        match &data[at..at + 4] {
            b"fmt " if end - body >= 16 => {
                format = Some((u16_at(body + 14), u16_at(body + 2) as usize, u32_at(body + 4)));
            }
            b"data" => {
                let (bits, channels, sample_rate) =
                    format.ok_or_else(|| invalid("samples come before their format"))?;
                let samples = match bits {
                    16 => data[body..end]
                        .as_chunks()
                        .0
                        .iter()
                        .map(|&bytes| f32::from(i16::from_le_bytes(bytes)) / 32768.0)
                        .collect(),
                    32 => data[body..end]
                        .as_chunks()
                        .0
                        .iter()
                        .map(|&bytes| f32::from_le_bytes(bytes))
                        .collect(),
                    _ => return Err(invalid("only 16-bit PCM and 32-bit float are supported")),
                };
                return Ok(Wav { sample_rate, channels: channels.max(1), samples });
            }
            _ => {}
        }
        at = body + size + size % 2;
    }
    Err(invalid("no samples found"))
}

pub fn write(path: impl AsRef<Path>, wav: &Wav) -> io::Result<()> {
    let bytes = (wav.samples.len() * 2) as u32;
    let frame = (wav.channels * 2) as u16;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(wav.channels as u16).to_le_bytes());
    out.extend_from_slice(&wav.sample_rate.to_le_bytes());
    out.extend_from_slice(&(wav.sample_rate * u32::from(frame)).to_le_bytes());
    out.extend_from_slice(&frame.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for x in &wav.samples {
        out.extend_from_slice(&((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    fs::write(path, out)
}
