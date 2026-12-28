//! Takes a song apart into voice, drums, bass and the rest.
//!
//! The work is done by SCNet, a neural network, which ONNX Runtime runs on the graphics card or on
//! the processor. Both are larger than all of Yapdeck, so they are downloaded when somebody wants
//! them (`yapdeck_sources::Sources::install_stems`) and loaded from there. Nothing is linked.

#[cfg(any(windows, test))]
mod helper;
mod network;
mod onnx;
mod resample;
mod song;
mod spectra;
#[cfg(any(windows, test))]
mod trouble;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use helper::help;

use std::{fmt, io, path::Path};

pub type Frame = [f32; 2];

/// Voice, drums, bass and the rest, in this order.
pub const PARTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// The graphics card if it gives the right results, otherwise the processor. The program has to
    /// call [`help`] when it starts, as a second one of it talks to the graphics card.
    Auto,
    Cpu,
    /// Only the graphics card, in this very process. For tests, as a bad driver takes it down.
    Gpu,
}

#[derive(Debug)]
pub enum Error {
    /// The library or the network does not work.
    Network(String),
    /// From the `write` of [`Splitter::split`].
    Write(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(what) => f.write_str(what),
            Self::Write(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

pub struct Splitter {
    network: network::Network,
}

impl Splitter {
    /// `folder` holds the unpacked library and model. Takes seconds, so keep it for the next song.
    ///
    /// The threads that help on the processor get the priority of the thread that calls this.
    pub fn open(folder: &Path, device: Device) -> Result<Self, Error> {
        let network = network::Network::open(folder, device)?;
        Ok(Self { network })
    }

    /// May change to `false` during a song, if the graphics card fails.
    pub fn uses_gpu(&self) -> bool {
        self.network.uses_gpu()
    }

    /// 48 kHz stereo in and out. `read` fills a buffer from a frame on and is only asked for frames
    /// of the song. `write` gets consecutive pieces, all four parts of the same length each time.
    /// `progress` gets 0..1 every 8 seconds of the song and returns false to cancel. Returns false
    /// if it was cancelled.
    ///
    /// The rest is the song minus the other three, so adding up all four gives the song again. That
    /// holds up to the rounding of `f32`; whoever stores the parts with less precision should store
    /// the first three and work out the rest from what was stored.
    pub fn split(
        &mut self,
        frames: i64,
        read: impl Fn(i64, &mut [Frame]),
        write: impl FnMut([&[Frame]; PARTS]) -> io::Result<()>,
        progress: impl FnMut(f32) -> bool,
    ) -> Result<bool, Error> {
        song::split(&mut self.network, frames, read, write, progress)
    }
}

/// Loads the library and the model and tries them on the processor, for right after a download.
/// Takes a few seconds, and lets go of the files afterwards.
pub fn check(folder: &Path) -> Result<(), Error> {
    network::Network::open(folder, Device::Cpu)?.try_out()
}
