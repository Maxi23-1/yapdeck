//! Plays a finished recording next to the decks, on the same way to everybody.

use crate::{
    action::MashupState,
    bin::{Bin, Waste},
    deck::ramp,
    knob::Knob,
    Frame, BLOCK, RATE,
};
use std::sync::Arc;
use yapdeck_studio::Pcm;

pub struct Player {
    pcm: Option<Arc<Pcm>>,
    /// Frame that is heard next.
    at: i64,
    playing: bool,
    level: Knob,
    /// Where it goes once it has fallen silent.
    next: Next,
    piece: Vec<Frame>,
}

enum Next {
    Stay,
    Jump(i64),
    Load(Arc<Pcm>, i64),
    Leave,
}

fn frame(pcm: &Pcm, seconds: f64) -> i64 {
    ((seconds.max(0.0) * f64::from(RATE)) as i64).min(pcm.frames())
}

impl Player {
    pub fn new() -> Self {
        Self {
            pcm: None,
            at: 0,
            playing: false,
            level: Knob::new(0.0),
            next: Next::Stay,
            piece: vec![[0.0; 2]; BLOCK],
        }
    }

    /// Begins at a moment, in seconds. The same recording goes there without beginning anew.
    pub fn play(&mut self, pcm: Arc<Pcm>, at: f64, bin: &mut Bin) {
        let at = frame(&pcm, at);
        let same = matches!(&self.pcm, Some(known) if Arc::ptr_eq(known, &pcm));
        let next = if same {
            bin.put(Waste::Mix(pcm));
            Next::Jump(at)
        } else {
            Next::Load(pcm, at)
        };
        self.replace(next, bin);
        self.playing = true;
        self.move_on(bin);
    }

    fn replace(&mut self, next: Next, bin: &mut Bin) {
        if let Next::Load(pcm, _) = std::mem::replace(&mut self.next, next) {
            bin.put(Waste::Mix(pcm));
        }
    }

    pub fn pause(&mut self, paused: bool) {
        let at_end = |pcm: &Arc<Pcm>| self.at >= pcm.frames();
        if !paused && matches!(self.next, Next::Stay) && self.pcm.as_ref().is_some_and(at_end) {
            self.next = Next::Jump(0);
        }
        self.playing = !paused && (self.pcm.is_some() || matches!(self.next, Next::Load(..)));
    }

    /// Fades out in a moment and lets go of the recording.
    pub fn stop(&mut self, bin: &mut Bin) {
        self.replace(Next::Leave, bin);
        self.playing = false;
        self.move_on(bin);
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Something of it is heard, or it still has to do something.
    pub fn is_busy(&self) -> bool {
        self.playing || !matches!(self.next, Next::Stay) || self.is_heard()
    }

    fn is_heard(&self) -> bool {
        self.level.set > 0.0
    }

    pub fn state(&self) -> Option<MashupState> {
        let at = match &self.next {
            Next::Stay => self.at,
            Next::Jump(at) | Next::Load(_, at) => *at,
            Next::Leave => return None,
        };
        if self.pcm.is_none() && !matches!(self.next, Next::Load(..)) {
            return None;
        }
        Some(MashupState {
            at: at as f64 / f64::from(RATE),
            playing: self.playing,
        })
    }

    /// Goes where it should, if nobody hears it now.
    fn move_on(&mut self, bin: &mut Bin) {
        if self.is_heard() {
            return;
        }
        match std::mem::replace(&mut self.next, Next::Stay) {
            Next::Stay => {}
            Next::Jump(at) => self.at = at,
            Next::Load(pcm, at) => {
                self.at = at;
                if let Some(old) = self.pcm.replace(pcm) {
                    bin.put(Waste::Mix(old));
                }
            }
            Next::Leave => {
                if let Some(old) = self.pcm.take() {
                    bin.put(Waste::Mix(old));
                }
            }
        }
    }

    pub fn render(&mut self, out: &mut [Frame], bin: &mut Bin) {
        // It falls silent within a block, moves, and comes back in the next one.
        self.move_on(bin);
        let wanted = self.playing && matches!(self.next, Next::Stay);
        self.level.rush(if wanted { 1.0 } else { 0.0 });
        let (from, to) = self.level.glide();
        let Some(pcm) = &self.pcm else { return };
        if from == 0.0 && to == 0.0 {
            return;
        }
        let piece = &mut self.piece[..out.len()];
        pcm.read(self.at, piece);
        self.at += out.len() as i64;
        ramp(piece, from, to);
        for (out, frame) in out.iter_mut().zip(piece.iter()) {
            out[0] += frame[0];
            out[1] += frame[1];
        }
        if self.at >= pcm.frames() {
            self.at = pcm.frames();
            self.playing = false;
        }
    }
}
