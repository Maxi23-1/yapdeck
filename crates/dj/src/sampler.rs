//! The user's own sounds on top of the mix, on the beat if they want.

use crate::Frame;
use std::sync::Arc;
use yapdeck_studio::Pcm;

/// More at once would only be noise.
const MOST: usize = 12;
/// A sound that is started again leaves within this many frames.
const LEAVE: f32 = 480.0;

struct Playing {
    pad: String,
    pcm: Arc<Pcm>,
    gain: f32,
    /// Frames until it starts.
    wait: usize,
    at: i64,
    /// Fading out, from 1 to 0.
    leaving: Option<f32>,
}

#[derive(Default)]
pub struct Sampler {
    playing: Vec<Playing>,
    scratch: Vec<Frame>,
}

impl Sampler {
    pub fn play(&mut self, pad: String, pcm: Arc<Pcm>, gain: f32, wait: usize) {
        self.stop(&pad);
        if self.playing.len() >= MOST {
            self.playing.remove(0);
        }
        self.playing.push(Playing {
            pad,
            pcm,
            gain,
            wait,
            at: 0,
            leaving: None,
        });
    }

    pub fn stop(&mut self, pad: &str) {
        for playing in self.playing.iter_mut().filter(|playing| playing.pad == pad) {
            playing.leaving = playing.leaving.or(Some(1.0));
        }
    }

    pub fn stop_all(&mut self) {
        for playing in &mut self.playing {
            playing.leaving = playing.leaving.or(Some(1.0));
        }
    }

    /// Pads that are heard or about to be.
    pub fn pads(&self) -> Vec<String> {
        let playing = self
            .playing
            .iter()
            .filter(|playing| playing.leaving.is_none());
        playing.map(|playing| playing.pad.clone()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.playing.is_empty()
    }

    pub fn render(&mut self, out: &mut [Frame]) {
        let scratch = &mut self.scratch;
        self.playing.retain_mut(|playing| {
            let skipped = playing.wait.min(out.len());
            playing.wait -= skipped;
            let out = &mut out[skipped..];
            scratch.resize(out.len(), [0.0; 2]);
            playing.pcm.read(playing.at, scratch);
            playing.at += out.len() as i64;
            for (out, frame) in out.iter_mut().zip(scratch.iter()) {
                let mut gain = playing.gain;
                if let Some(level) = &mut playing.leaving {
                    *level = (*level - 1.0 / LEAVE).max(0.0);
                    gain *= *level;
                }
                out[0] += frame[0] * gain;
                out[1] += frame[1] * gain;
            }
            playing.at < playing.pcm.frames() && playing.leaving != Some(0.0)
        });
    }
}
