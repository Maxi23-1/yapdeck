//! The sound editor behind the *Editor* page. Nothing here runs, and nothing is in memory, while no
//! project is open.
//!
//! A [`Project`] only describes what goes where. The audio is decoded once to files on disk
//! ([`Store`]), and a [`Mixer`] reads the stretches it needs while it plays, so a long song costs no
//! more memory than a short clip. Exporting runs the same mixer, so what you hear is what you get.

pub mod dj;
mod export;
mod media;
mod mixer;
mod parts;
mod project;
mod tone;
pub mod tools;
mod trial;

pub use export::{convert, export, render, save, AudioFile, Format};
pub use media::{link_or_copy, Pcm, Store, Writer, PEAK_FRAMES};
pub use mixer::{Live, Mixer, Region};
pub use parts::{PartsWriter, PARTS};
pub use project::{Clip, Line, Media, PartOf, Project, Tempo, Track};
pub use trial::{Trial, Tryout};

/// A stereo frame.
pub type Frame = [f32; 2];

const RATE: f64 = yapdeck_engine::RATE as f64;

fn frames(seconds: f64) -> i64 {
    (seconds * RATE).round() as i64
}
