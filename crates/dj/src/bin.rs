//! Things that are done with. Taking them apart can take a while, so the audio thread only collects
//! them, and somebody else does the rest.

use crate::{deck::Deck, look::Look, Frame, Track};
use std::sync::Arc;
use yapdeck_studio::Pcm;

#[allow(dead_code)]
pub enum Waste {
    Track(Arc<Track>),
    Look(Box<Look>),
    Mix(Arc<Pcm>),
    Sound(Arc<[Frame]>),
    Decks(Vec<Deck>),
}

pub struct Bin(Vec<Waste>);

impl Bin {
    pub fn new() -> Self {
        Self(Vec::with_capacity(32))
    }

    pub fn put(&mut self, waste: Waste) {
        // Nobody empties it while nothing plays, and then there is time.
        if self.0.len() < self.0.capacity() {
            self.0.push(waste);
        }
    }

    pub fn empty(&mut self) -> impl Iterator<Item = Waste> + '_ {
        self.0.drain(..)
    }
}
