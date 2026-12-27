//! What moves through the song. A record while it is scratched, spun or played at its own speed,
//! and a time-stretcher while the tempo is another one but the pitch should stay.

use crate::{
    stretch::Stretch,
    tape::{Loop, Tape, JOINT, PARTS, PIECE},
    vinyl::Vinyl,
    Frame, Track,
};
use std::sync::Arc;

struct Stretched {
    stretch: Box<Stretch>,
    /// The next frame that goes into the stretcher, which runs ahead of what is heard.
    fed: f64,
}

/// Memory that readers hand on to each other, because where they are made there is no time to ask
/// the system for some.
pub struct Buffers {
    vinyl: Vinyl,
    scratch: Vec<Frame>,
    before: Vec<Frame>,
}

impl Default for Buffers {
    fn default() -> Self {
        Self {
            vinyl: Vinyl::default(),
            scratch: vec![[0.0; 2]; PIECE],
            before: vec![[0.0; 2]; JOINT],
        }
    }
}

pub struct Reader {
    pub tape: Tape,
    vinyl: Vinyl,
    stretched: Option<Stretched>,
    /// Frame that comes out next.
    pub at: f64,
    /// Something of it was heard already.
    pub heard: bool,
}

impl Reader {
    pub fn record(track: Arc<Track>, parts: [f32; PARTS], at: f64, buffers: Buffers) -> Self {
        Self {
            tape: Tape::new(track, parts, buffers.scratch, buffers.before),
            vinyl: buffers.vinyl,
            stretched: None,
            at,
            heard: false,
        }
    }

    /// From here on through the stretcher. Only for one that nobody has heard yet.
    pub fn stretch(
        &mut self,
        mut stretch: Box<Stretch>,
        speed: f64,
        semitones: f32,
        looped: Option<Loop>,
    ) {
        self.at = self.at.round();
        stretch.set_pitch(semitones);
        let (past, lead) = stretch.around(speed);
        stretch.input.clear();
        stretch.input.resize(past + lead, [0.0; 2]);
        let at = self.at as i64;
        self.tape
            .read(at - past as i64, &mut stretch.input[..past], None);
        self.tape.read(at, &mut stretch.input[past..], looped);
        stretch.start(speed);
        let fed = self.at + lead as f64;
        self.stretched = Some(Stretched {
            stretch,
            fed: looped.map_or(fed, |looped| looped.wrap(fed)),
        });
    }

    pub fn is_stretched(&self) -> bool {
        self.stretched.is_some()
    }

    /// Gives back what is expensive to make.
    pub fn take_apart(self) -> (Buffers, Option<Box<Stretch>>, Arc<Track>) {
        let (track, scratch, before) = self.tape.take_apart();
        let buffers = Buffers {
            vinyl: self.vinyl,
            scratch,
            before,
        };
        let stretch = self.stretched.map(|stretched| stretched.stretch);
        (buffers, stretch, track)
    }

    pub fn set_pitch(&mut self, semitones: f32) {
        if let Some(stretched) = &mut self.stretched {
            stretched.stretch.set_pitch(semitones);
        }
    }

    /// Whether what was already read ahead would be wrong with another loop.
    pub fn disagrees(&self, old: Option<Loop>, new: Option<Loop>) -> bool {
        let Some(Stretched { fed, .. }) = &self.stretched else {
            return false;
        };
        // The end of a loop is behind the reader, or the reader has just gone through one.
        let passed = |looped: Option<Loop>| {
            looped.is_some_and(|looped| {
                let seam = looped.to as f64 - 256.0;
                self.at < looped.to as f64 && (*fed < self.at || *fed >= seam)
            })
        };
        passed(old) || passed(new)
    }

    pub fn render(&mut self, first: f64, last: f64, looped: Option<Loop>, out: &mut [Frame]) {
        self.heard = true;
        let Some(Stretched { stretch, fed }) = &mut self.stretched else {
            self.at = self
                .vinyl
                .render(&mut self.tape, self.at, first, last, looped, out);
            return;
        };
        let way = (first + last) / 2.0 * out.len() as f64;
        let next = *fed + way;
        let count = (next.floor() - fed.floor()).max(0.0) as usize;
        stretch.input.clear();
        stretch.input.resize(count, [0.0; 2]);
        self.tape
            .read(fed.floor() as i64, &mut stretch.input, looped);
        // A change of speed is heard a little after it was asked for.
        let heard = stretch.process(out, (first + last) / 2.0);
        let wrap = |at: f64| looped.map_or(at, |looped| looped.wrap(at));
        *fed = wrap(next);
        self.at = wrap(self.at + heard);
    }
}
