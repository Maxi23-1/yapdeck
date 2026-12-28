//! The tempo changes and the pitch stays, for a deck that plays.

use crate::{Frame, BLOCK, RATE};
use std::collections::VecDeque;
use yapdeck_stretch::{Pitch, Shape};

/// More than this never has to be read ahead at once: the start at four times the speed.
const FASTEST: f64 = 6.0;

pub struct Stretch {
    inner: yapdeck_stretch::Stretch,
    /// The speeds it was asked for, which are heard only a little later: frames and speed.
    coming: VecDeque<(usize, f64)>,
    /// What goes in next.
    pub input: Vec<Frame>,
}

impl Default for Stretch {
    fn default() -> Self {
        let inner = yapdeck_stretch::Stretch::new(2, Shape::live(RATE));
        let blocks = inner.latency().1 / BLOCK + 40;
        let most = inner.past(FASTEST) + inner.lead(FASTEST);
        Self {
            inner,
            coming: VecDeque::with_capacity(blocks),
            input: Vec::with_capacity(most),
        }
    }
}

impl Stretch {
    pub fn set_pitch(&mut self, semitones: f32) {
        self.inner.set_pitch(Pitch {
            semitones,
            keep_formants: false,
        });
    }

    /// Frames of the song that [`Self::start`] wants from before and after the place it starts at.
    pub fn around(&self, speed: f64) -> (usize, usize) {
        (self.inner.past(speed), self.inner.lead(speed))
    }

    /// `input` holds what [`Self::around`] asked for.
    pub fn start(&mut self, speed: f64) {
        self.inner.start(self.input.as_flattened(), speed);
        self.coming.clear();
        self.coming.push_back((self.inner.latency().1, speed));
    }

    /// Tells how far the song went in what comes out now.
    pub fn process(&mut self, out: &mut [Frame], speed: f64) -> f64 {
        self.inner
            .process(self.input.as_flattened(), out.as_flattened_mut());
        self.coming.push_back((out.len(), speed));
        let (mut left, mut way) = (out.len(), 0.0);
        while let Some((frames, speed)) = self.coming.front_mut() {
            let count = left.min(*frames);
            way += count as f64 * *speed;
            *frames -= count;
            left -= count;
            if *frames > 0 {
                break;
            }
            self.coming.pop_front();
        }
        way
    }
}
