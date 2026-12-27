//! What moves through the song. A record while it is scratched, spun or played at its own speed,
//! and a time-stretcher while the tempo is another one but the pitch should stay.

use crate::{
    stretch::Stretch,
    tape::{Loop, Tape},
    vinyl::Vinyl,
    Frame,
};

pub enum Mode {
    Record(Vinyl),
    Stretched {
        stretch: Box<Stretch>,
        /// The next frame that goes into the stretcher, which runs ahead of what is heard.
        fed: f64,
    },
}

pub struct Reader {
    pub tape: Tape,
    mode: Mode,
    /// Frame that is heard next.
    pub at: f64,
    /// Something of it was heard already.
    pub heard: bool,
    input: Vec<Frame>,
}

impl Reader {
    pub fn record(tape: Tape, at: f64) -> Self {
        Self {
            tape,
            mode: Mode::Record(Vinyl::default()),
            at,
            heard: false,
            input: Vec::new(),
        }
    }

    pub fn stretched(
        mut tape: Tape,
        at: f64,
        mut stretch: Box<Stretch>,
        speed: f64,
        semitones: f32,
        looped: Option<Loop>,
    ) -> Self {
        let at = at.round();
        stretch.set_pitch(semitones);
        let (past, lead) = stretch.around(speed);
        let mut input = vec![[0.0; 2]; past + lead];
        tape.read(at as i64 - past as i64, &mut input[..past], None);
        tape.read(at as i64, &mut input[past..], looped);
        stretch.start(&input, speed);
        let fed = at + lead as f64;
        Self {
            tape,
            mode: Mode::Stretched {
                stretch,
                fed: looped.map_or(fed, |looped| looped.wrap(fed)),
            },
            at,
            heard: false,
            input,
        }
    }

    pub fn is_stretched(&self) -> bool {
        matches!(self.mode, Mode::Stretched { .. })
    }

    /// Gives back what is expensive to make.
    pub fn into_stretch(self) -> Option<Box<Stretch>> {
        match self.mode {
            Mode::Stretched { stretch, .. } => Some(stretch),
            Mode::Record(_) => None,
        }
    }

    pub fn set_pitch(&mut self, semitones: f32) {
        if let Mode::Stretched { stretch, .. } = &mut self.mode {
            stretch.set_pitch(semitones);
        }
    }

    /// Whether what was already read ahead would be wrong with another loop.
    pub fn disagrees(&self, old: Option<Loop>, new: Option<Loop>) -> bool {
        let Mode::Stretched { fed, .. } = &self.mode else {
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
        match &mut self.mode {
            Mode::Record(vinyl) => {
                self.at = vinyl.render(&mut self.tape, self.at, first, last, looped, out);
            }
            Mode::Stretched { stretch, fed } => {
                let way = (first + last) / 2.0 * out.len() as f64;
                let next = *fed + way;
                let count = (next.floor() - fed.floor()).max(0.0) as usize;
                self.input.resize(count, [0.0; 2]);
                self.tape.read(fed.floor() as i64, &mut self.input, looped);
                // A change of speed is heard a little after it was asked for.
                let heard = stretch.process(&self.input, out, (first + last) / 2.0);
                let wrap = |at: f64| looped.map_or(at, |looped| looped.wrap(at));
                *fed = wrap(next);
                self.at = wrap(self.at + heard);
            }
        }
    }
}
