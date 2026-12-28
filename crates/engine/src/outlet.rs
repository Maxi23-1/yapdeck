//! One place sound comes out of: the headphones, or the microphone.
//!
//! An outlet is pulled by whoever owns its clock. It mixes the rings that the feeder keeps full and
//! reports back through [`VoiceControl`].

use crate::{resample::Resampler, RATE};
use rtrb::Consumer;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*},
    Arc,
};

/// Sounds beyond this many at once are refused.
pub const MAX_VOICES: usize = 48;

#[derive(Default)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Relaxed);
    }
    /// Keeps the highest value until someone takes it.
    pub fn raise(&self, value: f32) {
        if value > self.get() {
            self.set(value);
        }
    }
    pub fn take(&self) -> f32 {
        f32::from_bits(self.0.swap(0, Relaxed))
    }
}

/// Shared between the feeder, which steers a sound, and the outlet, which plays it.
pub struct VoiceControl {
    pub gain: AtomicF32,
    /// Per-sample smoothing of gain changes: higher is faster.
    pub glide: AtomicF32,
    /// How much of a long fade passes with each frame: up at the start of a sound, down at its end.
    pub ramp: AtomicF32,
    pub paused: AtomicBool,
    pub stopping: AtomicBool,
    /// The feeder has written the last sample.
    pub complete: AtomicBool,
    /// The outlet has played the last sample, or faded out.
    pub finished: AtomicBool,
    pub frames_played: AtomicU64,
    /// The outlet needed more than there was, until somebody looks.
    pub ran_dry: AtomicBool,
}

pub fn glide_for(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(0.001) * 0.25 * RATE as f32)).exp()
}

impl VoiceControl {
    pub fn new(gain: f32) -> Arc<Self> {
        Arc::new(Self {
            gain: AtomicF32::new(gain),
            glide: AtomicF32::new(glide_for(0.02)),
            ramp: AtomicF32::new(0.0),
            paused: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            complete: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            frames_played: AtomicU64::new(0),
            ran_dry: AtomicBool::new(false),
        })
    }

    pub fn stop(&self, fade: f32) {
        self.glide.set(glide_for(fade));
        self.stopping.store(true, Release);
    }

    /// Rises from silence. Has to be set before the outlet gets the voice.
    pub fn rise(&self, seconds: f32) {
        if seconds > 0.0 {
            self.ramp.set(1.0 / (seconds * RATE as f32));
        }
    }

    /// Falls to silence and ends there, wherever the sound is.
    pub fn fall(&self, seconds: f32) {
        self.ramp.set(-1.0 / (seconds.max(0.001) * RATE as f32));
    }
}

pub struct Voice {
    ring: Consumer<f32>,
    control: Arc<VoiceControl>,
    gain: f32,
    /// How far a long fade is, 0 to 1.
    level: f32,
}

/// Two sounds that cross keep about the same loudness together.
fn faded(level: f32) -> f32 {
    level * (2.0 - level)
}

impl Voice {
    pub fn new(ring: Consumer<f32>, control: Arc<VoiceControl>) -> Self {
        let gain = control.gain.get();
        let level = if control.ramp.get() > 0.0 { 0.0 } else { 1.0 };
        Self {
            ring,
            control,
            gain,
            level,
        }
    }

    /// Adds this voice to `out`. Returns false once there is nothing left to play.
    fn mix(&mut self, out: &mut [f32]) -> bool {
        let control = &*self.control;
        let stopping = control.stopping.load(Acquire);
        let halted = stopping || control.paused.load(Relaxed);
        let target = if halted { 0.0 } else { control.gain.get() };
        if halted && self.gain < 1e-4 {
            return !stopping;
        }
        // Read before the ring: a sound is over only if it was complete and then ran dry.
        let complete = control.complete.load(Acquire);
        let count = self.ring.slots().min(out.len()) & !1;
        let glide = control.glide.get();
        let ramp = control.ramp.get();
        if let Ok(chunk) = self.ring.read_chunk(count) {
            let (first, second) = chunk.as_slices();
            let samples = first.iter().chain(second);
            let mut left = true;
            for (to, sample) in out.iter_mut().zip(samples) {
                if left {
                    self.gain += (target - self.gain) * glide;
                    self.level = (self.level + ramp).clamp(0.0, 1.0);
                }
                left = !left;
                *to += sample * self.gain * faded(self.level);
            }
            chunk.commit_all();
        }
        control.frames_played.fetch_add(count as u64 / 2, Relaxed);
        if count < out.len() && !complete {
            control.ran_dry.store(true, Relaxed);
        }
        let gone = ramp < 0.0 && self.level <= 0.0;
        !gone && !(complete && self.ring.is_empty())
    }

    fn skip_backlog(&mut self) {
        let count = self.ring.slots();
        if let Ok(chunk) = self.ring.read_chunk(count) {
            chunk.commit_all();
        }
        self.control
            .frames_played
            .fetch_add(count as u64 / 2, Relaxed);
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.control.finished.store(true, Release);
    }
}

/// The set of sounds currently going out through one outlet.
pub struct Outlet {
    voices: Vec<Voice>,
}

impl Outlet {
    pub fn new() -> Self {
        Self {
            voices: Vec::with_capacity(MAX_VOICES),
        }
    }

    pub fn add(&mut self, voice: Voice) {
        if self.voices.len() < MAX_VOICES {
            self.voices.push(voice);
        }
    }

    pub fn is_silent(&self) -> bool {
        self.voices.is_empty()
    }

    /// Adds every voice to `out`, 48 kHz interleaved stereo. Finished voices go to `retired`.
    pub fn mix(&mut self, out: &mut [f32], mut retired: impl FnMut(Voice)) {
        let mut index = 0;
        while index < self.voices.len() {
            if self.voices[index].mix(out) {
                index += 1;
            } else {
                retired(self.voices.swap_remove(index));
            }
        }
    }

    /// Drops what piled up while nobody was listening, so sounds resume in step.
    pub fn skip_backlog(&mut self) {
        self.voices.iter_mut().for_each(Voice::skip_backlog);
    }
}

/// What a [`LiveFeed`] is made of: single samples, or pairs of them for stereo.
pub trait Frame<const C: usize>: Copy {
    fn channels(self) -> [f32; C];
}

impl Frame<1> for f32 {
    fn channels(self) -> [f32; 1] {
        [self]
    }
}

impl Frame<2> for [f32; 2] {
    fn channels(self) -> [f32; 2] {
        self
    }
}

/// Live audio crossing from one device clock to another.
///
/// The two clocks never agree exactly. The reader therefore plays very slightly faster or slower,
/// by an inaudible amount, to keep the queue at a steady length. Every time the queue runs dry it is
/// allowed to grow, because some devices deliver in larger or less regular portions than others.
pub struct LiveFeed<F = f32, const C: usize = 1> {
    ring: Consumer<F>,
    resampler: Resampler<C>,
    step: f64,
    /// Queue length to aim for, in input frames.
    target: f64,
    longest: f64,
    /// Input frames beyond the target that are too many to catch up with bit by bit.
    spare: f64,
    fill: f64,
    primed: bool,
}

impl<F: Frame<C>, const C: usize> LiveFeed<F, C> {
    pub fn new(ring: Consumer<F>, from: u32, to: u32, delay: f32) -> Self {
        let target = (delay * from as f32) as f64;
        Self {
            ring,
            resampler: Resampler::new(from as f64, to as f64),
            step: from as f64 / to as f64,
            target,
            longest: (target * 2.5).max(from as f64 * 0.08),
            spare: from as f64 * 0.15,
            fill: target,
            primed: false,
        }
    }

    pub fn set_rates(&mut self, from: u32, to: u32) {
        self.step = from as f64 / to as f64;
        self.resampler = Resampler::new(from as f64, to as f64);
    }

    /// Calls `write` with each output frame.
    pub fn pull(&mut self, frames: usize, mut write: impl FnMut(usize, [f32; C])) {
        let queued = self.ring.slots() as f64;
        if !self.primed {
            if queued < self.target {
                return;
            }
            self.primed = true;
            self.fill = queued;
        }
        if queued > (self.target * 6.0).min(self.target + self.spare) {
            let excess = (queued - self.target) as usize;
            if let Ok(chunk) = self.ring.read_chunk(excess) {
                chunk.commit_all();
            }
            self.fill = self.target;
        }
        self.fill += (self.ring.slots() as f64 - self.fill) * 0.02;
        let error = ((self.fill - self.target) / self.target).clamp(-1.0, 1.0);
        self.resampler.set_step(self.step * (1.0 + error * 0.004));
        for frame in 0..frames {
            while self.resampler.hungry() {
                match self.ring.pop() {
                    Ok(frame) => self.resampler.push(frame.channels()),
                    Err(_) => {
                        self.primed = false;
                        self.target = (self.target * 1.4).min(self.longest);
                        return;
                    }
                }
            }
            write(frame, self.resampler.pop());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    fn voice(samples: &[f32], complete: bool) -> (Voice, Arc<VoiceControl>) {
        let (mut tx, rx) = RingBuffer::new(4096);
        samples.iter().for_each(|s| tx.push(*s).unwrap());
        let control = VoiceControl::new(1.0);
        control.complete.store(complete, Relaxed);
        (Voice::new(rx, control.clone()), control)
    }

    #[test]
    fn plays_to_the_end_then_retires() {
        let (voice, control) = voice(&[0.5; 600], true);
        let mut outlet = Outlet::new();
        outlet.add(voice);
        let mut out = [0.0; 512];
        outlet.mix(&mut out, drop);
        assert!(out.iter().all(|s| (*s - 0.5).abs() < 1e-6));
        outlet.mix(&mut out, drop);
        assert!(outlet.is_silent());
        assert!(control.finished.load(Relaxed));
        assert_eq!(control.frames_played.load(Relaxed), 300);
    }

    #[test]
    fn a_feed_adapts_to_irregular_deliveries() {
        // 40 ms at once, read in portions of 10 ms.
        let (mut tx, rx) = RingBuffer::new(12_000);
        let mut feed = LiveFeed::new(rx, 48_000, 48_000, 0.015);
        let mut gaps = Vec::new();
        for turn in 0..400 {
            if turn % 4 == 0 {
                (0..1920).for_each(|_| tx.push(0.5).unwrap());
            }
            let mut written = 0;
            feed.pull(480, |_, _| written += 1);
            if written < 480 {
                gaps.push(turn);
            }
        }
        assert!(gaps.iter().all(|turn| *turn < 100), "{gaps:?}");
    }

    #[test]
    fn an_empty_ring_is_not_the_end_until_the_feeder_says_so() {
        let (voice, control) = voice(&[0.5; 100], false);
        let mut outlet = Outlet::new();
        outlet.add(voice);
        let mut out = [0.0; 512];
        outlet.mix(&mut out, drop);
        outlet.mix(&mut out, drop);
        assert!(!outlet.is_silent());
        control.complete.store(true, Relaxed);
        outlet.mix(&mut out, drop);
        assert!(outlet.is_silent());
    }

    #[test]
    fn crossing_sounds_keep_their_loudness() {
        // 10 ms, shorter than what is in the ring, so that only the fade can end it.
        let (out, leaving) = voice(&[0.5; 2000], false);
        leaving.fall(0.01);
        let (mut tx, rx) = RingBuffer::new(4096);
        (0..2000).for_each(|_| tx.push(0.5).unwrap());
        let coming = VoiceControl::new(1.0);
        coming.rise(0.01);
        let mut outlet = Outlet::new();
        let mut first = [0.0; 960];
        outlet.add(Voice::new(rx, coming));
        outlet.mix(&mut first, drop);
        assert!(first[0] < 0.01 && first[959] > 0.499);
        assert!(first
            .as_chunks::<2>()
            .0
            .windows(2)
            .all(|w| w[0][0] <= w[1][0]));

        let mut outlet = Outlet::new();
        let mut second = [0.0; 960];
        outlet.add(out);
        outlet.mix(&mut second, drop);
        assert!(second[0] > 0.499 && second[959] < 0.01);
        outlet.mix(&mut [0.0; 64], drop);
        assert!(outlet.is_silent() && leaving.finished.load(Relaxed));
        for (a, b) in first.iter().zip(&second) {
            let power = (a * a + b * b) / 0.25;
            assert!((0.95..1.15).contains(&power), "{power}");
        }
    }

    #[test]
    fn stopping_fades_without_a_step() {
        let (voice, control) = voice(&[0.8; 4096], false);
        let mut outlet = Outlet::new();
        outlet.add(voice);
        let mut out = [0.0; 64];
        outlet.mix(&mut out, drop);
        control.stop(0.01);
        let mut last = 0.8;
        while !outlet.is_silent() {
            let mut out = [0.0; 64];
            outlet.mix(&mut out, drop);
            for sample in out.iter().step_by(2) {
                assert!(last - sample < 0.02, "{last} to {sample}");
                last = *sample;
            }
        }
        assert!(last < 0.001);
    }

    #[test]
    fn live_feed_follows_a_drifting_clock() {
        // The writer runs 0.1% fast. The queue must settle instead of growing or running dry.
        let (mut tx, rx) = RingBuffer::new(48000);
        let mut feed = LiveFeed::new(rx, 48000, 48000, 0.02);
        let (mut owed, mut gaps) = (0.0, 0);
        for block in 0..6000 {
            owed += 480.48;
            while owed >= 1.0 {
                let _ = tx.push(0.5);
                owed -= 1.0;
            }
            let mut written = 0;
            feed.pull(480, |_, _| written += 1);
            if block > 10 && written < 480 {
                gaps += 1;
            }
        }
        let queued = 48000 - tx.slots();
        assert_eq!(gaps, 0);
        assert!((400..2400).contains(&queued), "{queued} queued");
    }
}
