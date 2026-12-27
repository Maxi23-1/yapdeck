//! Values that move, and the hands that move them.

use crate::tape::PARTS;

/// A value that glides to where it is set, once for each block.
#[derive(Clone, Copy, Debug)]
pub struct Knob {
    pub set: f32,
    now: f32,
    /// It has to be there by the end of the next block.
    hurry: bool,
}

impl Knob {
    pub fn new(value: f32) -> Self {
        Self {
            set: value,
            now: value,
            hurry: false,
        }
    }

    /// Where it was and where it gets to in this block.
    pub fn glide(&mut self) -> (f32, f32) {
        let from = self.now;
        let step = (self.set - from) * 0.32;
        let is_there = std::mem::take(&mut self.hurry) || (self.set - from).abs() < 1e-3;
        self.now = if is_there { self.set } else { from + step };
        (from, self.now)
    }

    pub fn jump(&mut self, value: f32) {
        (self.set, self.now) = (value, value);
    }

    /// Moves within a single block, which is as fast as it goes without a click.
    pub fn rush(&mut self, value: f32) {
        (self.set, self.hurry) = (value, true);
    }

    /// Is at once where it was going.
    pub fn settle(&mut self) {
        self.now = self.set;
    }
}

/// What the program does to a deck, on top of what the user does. The knobs of the user stay where
/// they are.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub gain: Knob,
    pub bands: [Knob; 3],
    pub sweep: Knob,
    pub parts: [Knob; PARTS],
    /// Everything but the drums ducks on every beat, 0 to 1.
    pub pump: Knob,
}

impl Layer {
    pub fn new() -> Self {
        Self {
            gain: Knob::new(1.0),
            bands: [Knob::new(1.0); 3],
            sweep: Knob::new(0.0),
            parts: [Knob::new(1.0); PARTS],
            pump: Knob::new(0.0),
        }
    }

    fn each(&mut self, mut change: impl FnMut(&mut Knob, f32)) {
        change(&mut self.gain, 1.0);
        self.bands.iter_mut().for_each(|knob| change(knob, 1.0));
        self.parts.iter_mut().for_each(|knob| change(knob, 1.0));
        change(&mut self.sweep, 0.0);
        change(&mut self.pump, 0.0);
    }

    /// Lets go of everything, softly.
    pub fn ease(&mut self) {
        self.each(|knob, rest| knob.set = rest);
    }

    /// The same within a block.
    pub fn rush(&mut self) {
        self.each(Knob::rush);
    }

    /// The same at once, for a deck that is silent.
    pub fn reset(&mut self) {
        self.each(Knob::jump);
    }

    pub fn settle(&mut self) {
        self.each(|knob, _| knob.settle());
    }
}
