//! Sound for the headphones that is made live on somebody else's thread, such as the DJ decks.
//!
//! The ring is kept nearly empty, so that whoever turns a knob hears it at once. When the device
//! changes, the player puts a fresh ring behind the same feed.

use crate::{
    outlet::{Voice, VoiceControl},
    RATE,
};
use rtrb::{Producer, RingBuffer};
use std::sync::{
    atomic::{AtomicBool, Ordering::*},
    Arc, Mutex, MutexGuard, PoisonError,
};

/// Room in the ring, in frames. How much of it is used is up to the maker.
const ROOM: usize = RATE as usize / 4;

/// Where to write what is made. Taken off the air when it is dropped.
pub struct Feed(pub(crate) Arc<Shared>);

pub(crate) struct Shared {
    side: Mutex<Side>,
    closed: AtomicBool,
}

struct Side {
    ring: Option<Producer<f32>>,
    control: Arc<VoiceControl>,
}

/// How much is waiting to be played, in frames, or `None` while there is no device to play it on.
pub type Waiting = Option<usize>;

impl Feed {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Shared {
            side: Mutex::new(Side {
                ring: None,
                control: VoiceControl::new(1.0),
            }),
            closed: AtomicBool::new(false),
        }))
    }

    pub fn waiting(&self) -> Waiting {
        let side = self.0.lock();
        let ring = side.ring.as_ref()?;
        Some((ring.buffer().capacity() - ring.slots()) / 2)
    }

    /// What does not fit is lost, which only happens if nobody listens.
    pub fn write(&self, audio: &[[f32; 2]]) {
        let mut side = self.0.lock();
        let Some(ring) = &mut side.ring else { return };
        let samples = audio.as_flattened();
        let count = samples.len().min(ring.slots()) & !1;
        if let Ok(chunk) = ring.write_chunk_uninit(count) {
            chunk.fill_from_iter(samples[..count].iter().copied());
        }
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.0.closed.store(true, Release);
        let mut side = self.0.lock();
        side.control.stop(0.02);
        // Nothing more comes, so it is over once the ring is empty, however loud it still is.
        side.control.complete.store(true, Release);
        side.ring = None;
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Side> {
        self.side.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Acquire)
    }

    pub fn is_hooked(&self) -> bool {
        self.lock().ring.is_some()
    }

    /// A voice for the outlet that plays this from now on.
    pub fn hook(&self, gain: f32) -> Voice {
        let (tx, rx) = RingBuffer::new(ROOM * 2);
        let mut side = self.lock();
        side.control = VoiceControl::new(gain);
        side.ring = Some(tx);
        Voice::new(rx, side.control.clone())
    }

    pub fn unhook(&self) {
        self.lock().ring = None;
    }

    pub fn set_gain(&self, gain: f32) {
        self.lock().control.gain.set(gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outlet::Outlet;

    #[test]
    fn plays_what_is_written_and_ends_when_dropped() {
        let feed = Feed::new();
        assert_eq!(feed.waiting(), None);
        let mut outlet = Outlet::new();
        outlet.add(feed.0.hook(1.0));
        feed.write(&[[0.5, -0.5]; 100]);
        assert_eq!(feed.waiting(), Some(100));
        let mut out = [0.0; 128];
        outlet.mix(&mut out, drop);
        assert!((out[0] - 0.5).abs() < 1e-6 && (out[1] + 0.5).abs() < 1e-6);
        assert_eq!(feed.waiting(), Some(36));

        let shared = feed.0.clone();
        drop(feed);
        assert!(shared.is_closed());
        for _ in 0..200 {
            outlet.mix(&mut [0.0; 128], drop);
        }
        assert!(outlet.is_silent());
    }
}
