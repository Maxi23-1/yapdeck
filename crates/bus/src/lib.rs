//! Memory shared by the app and the component that lives inside the Windows audio engine.
//!
//! The component runs in another process, under another account, on a real-time thread. Both sides
//! therefore talk through plain atomics only. Each capture stream owns a [`Slot`] with two rings:
//! the microphone going out to the app, and the app's audio coming back.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

#[cfg(windows)]
mod section;
#[cfg(windows)]
pub use section::{now_ms, Section};

pub const MAGIC: u32 = 0x5941_5042;
/// Bumped whenever the layout changes. A component from another version is ignored by the app.
pub const VERSION: u32 = 1;
pub const SLOTS: usize = 8;
/// Frames per ring. A power of two, long enough for 85 ms at 192 kHz.
pub const RING: usize = 16384;

/// The component keeps using the app's audio only while its heartbeat is this recent.
pub const APP_TIMEOUT_MS: u64 = 250;
/// A slot whose stream has not ticked for this long is free to be taken over.
pub const SLOT_TIMEOUT_MS: u64 = 3000;

/// What the component does with each block of microphone audio.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Leave the microphone alone.
    Pass = 0,
    /// Add the app's audio on top of the microphone.
    Mix = 1,
    /// Send the app's audio instead of the microphone.
    Replace = 2,
}

impl Mode {
    pub fn from_raw(value: u32) -> Self {
        match value {
            1 => Mode::Mix,
            2 => Mode::Replace,
            _ => Mode::Pass,
        }
    }
}

#[repr(C)]
pub struct Bus {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    /// Milliseconds since boot, refreshed by the app.
    pub app_heartbeat: AtomicU64,
    pub slots: [Slot; SLOTS],
}

#[repr(C)]
pub struct Slot {
    /// Non-zero while a stream owns this slot. Unique per stream.
    pub owner: AtomicU64,
    pub heartbeat: AtomicU64,
    pub sample_rate: AtomicU32,
    pub block: AtomicU32,
    pub mode: AtomicU32,
    /// Microphone level in [`Mode::Mix`], as `f32` bits.
    pub mic_gain: AtomicU32,
    pub underruns: AtomicU32,
    _pad: AtomicU32,
    pub mic: Ring,
    pub mix: Ring,
}

/// Single-producer, single-consumer ring of mono samples.
#[repr(C)]
pub struct Ring {
    written: AtomicU64,
    read: AtomicU64,
    data: [AtomicU32; RING],
}

impl Ring {
    pub fn clear(&self) {
        self.written.store(0, Relaxed);
        self.read.store(0, Release);
    }

    pub fn available(&self) -> usize {
        let pending = self
            .written
            .load(Acquire)
            .saturating_sub(self.read.load(Acquire));
        pending.min(RING as u64) as usize
    }

    /// Appends samples. A reader that has stopped is overwritten rather than waited for.
    pub fn push(&self, samples: impl Iterator<Item = f32>) {
        let mut at = self.written.load(Relaxed);
        for sample in samples {
            self.data[at as usize % RING].store(sample.to_bits(), Relaxed);
            at += 1;
        }
        self.written.store(at, Release);
    }

    /// Fills `out` and returns true, or returns false and takes nothing if there is not enough.
    pub fn pop(&self, out: &mut [f32]) -> bool {
        let written = self.written.load(Acquire);
        let mut at = self.read.load(Relaxed);
        if written.saturating_sub(at) < out.len() as u64 {
            return false;
        }
        // The writer lapped us: resume from the newest audio.
        if written - at > RING as u64 {
            at = written - out.len() as u64;
        }
        for sample in out.iter_mut() {
            *sample = f32::from_bits(self.data[at as usize % RING].load(Relaxed));
            at += 1;
        }
        self.read.store(at, Release);
        true
    }

    /// Drops the oldest samples until at most `keep` remain.
    pub fn trim(&self, keep: usize) {
        let written = self.written.load(Acquire);
        let read = self.read.load(Relaxed);
        self.read
            .store(read.max(written.saturating_sub(keep as u64)), Release);
    }
}

impl Slot {
    pub fn is_live(&self, now: u64) -> bool {
        self.owner.load(Acquire) != 0
            && now.saturating_sub(self.heartbeat.load(Relaxed)) < SLOT_TIMEOUT_MS
    }

    pub fn set_mode(&self, mode: Mode, mic_gain: f32) {
        self.mic_gain.store(mic_gain.to_bits(), Relaxed);
        self.mode.store(mode as u32, Release);
    }

    pub fn mode(&self) -> Mode {
        Mode::from_raw(self.mode.load(Acquire))
    }
}

impl Bus {
    pub fn is_compatible(&self) -> bool {
        self.magic.load(Acquire) == MAGIC && self.version.load(Relaxed) == VERSION
    }

    /// Claims a free slot, or one whose stream died without letting go.
    pub fn claim(&self, owner: u64, now: u64) -> Option<usize> {
        self.slots.iter().position(|slot| {
            let current = slot.owner.load(Acquire);
            if current != 0 && slot.is_live(now) {
                return false;
            }
            let won = slot
                .owner
                .compare_exchange(current, owner, AcqRel, Relaxed)
                .is_ok();
            if won {
                slot.heartbeat.store(now, Relaxed);
                slot.set_mode(Mode::Pass, 1.0);
                slot.underruns.store(0, Relaxed);
                slot.mic.clear();
                slot.mix.clear();
            }
            won
        })
    }

    pub fn release(&self, index: usize, owner: u64) {
        let _ = self.slots[index]
            .owner
            .compare_exchange(owner, 0, AcqRel, Relaxed);
    }

    pub fn app_alive(&self, now: u64) -> bool {
        now.saturating_sub(self.app_heartbeat.load(Relaxed)) < APP_TIMEOUT_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus() -> Box<Bus> {
        // All-zero bytes are a valid `Bus`, exactly what a fresh section contains.
        unsafe { Box::<Bus>::new_zeroed().assume_init() }
    }

    #[test]
    fn ring_round_trips_and_refuses_partial_reads() {
        let bus = bus();
        let ring = &bus.slots[0].mic;
        ring.push([0.1, 0.2, 0.3].into_iter());
        let mut out = [0.0; 4];
        assert!(!ring.pop(&mut out));
        assert_eq!(ring.available(), 3);
        assert!(ring.pop(&mut out[..3]));
        assert_eq!(out, [0.1, 0.2, 0.3, 0.0]);
    }

    #[test]
    fn lapped_reader_jumps_to_newest_audio() {
        let bus = bus();
        let ring = &bus.slots[0].mix;
        ring.push((0..RING + 100).map(|n| n as f32));
        let mut out = [0.0; 2];
        assert!(ring.pop(&mut out));
        assert_eq!(out, [(RING + 98) as f32, (RING + 99) as f32]);
    }

    #[test]
    fn slots_are_reused_only_when_stale() {
        let bus = bus();
        assert_eq!(bus.claim(1, 10_000), Some(0));
        assert_eq!(bus.claim(2, 10_000), Some(1));
        assert_eq!(bus.claim(3, 10_000 + SLOT_TIMEOUT_MS), Some(0));
        bus.release(0, 1);
        assert_eq!(bus.slots[0].owner.load(Relaxed), 3);
    }
}
