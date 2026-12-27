//! Plays audio that arrives live, such as another program's, on a device of its own.

use crate::{
    devices::{self, Direction, OpenStream},
    outlet::{glide_for, AtomicF32, LiveFeed},
    soft_clip, Limiter, RATE,
};
use rtrb::{Producer, RingBuffer};
use std::sync::Arc;

/// Queue kept between the two clocks, in seconds.
const DELAY: f32 = 0.02;

pub struct LiveOutput {
    stream: OpenStream,
    gain: Arc<AtomicF32>,
}

impl LiveOutput {
    /// Opens the device, or the system's default, and returns where to write stereo at [`RATE`].
    /// It starts silent, until [`Self::set_gain`].
    pub fn open(device: Option<&str>) -> Option<(Producer<[f32; 2]>, Self)> {
        let device = devices::find(device, Direction::Output)?;
        let (tx, rx) = RingBuffer::new(RATE as usize / 4);
        let gain = Arc::new(AtomicF32::new(0.0));
        let target = gain.clone();
        let stream = devices::open_output(&device, move |rate| {
            let mut feed: LiveFeed<[f32; 2], 2> = LiveFeed::new(rx, RATE, rate, DELAY);
            let mut limiter = Limiter::new(rate);
            let glide = glide_for(0.05);
            let mut gain = 0.0;
            move |out: &mut [f32]| {
                let target = target.get();
                feed.pull(out.len() / 2, |frame, [left, right]| {
                    gain += (target - gain) * glide;
                    out[frame * 2] = left * gain;
                    out[frame * 2 + 1] = right * gain;
                });
                limiter.stereo(out);
                out.iter_mut()
                    .for_each(|sample| *sample = soft_clip(*sample));
            }
        });
        let stream = stream.ok()?;
        Some((tx, Self { stream, gain }))
    }

    /// Far above 1.0 is fine: a limiter keeps loud parts from breaking up.
    pub fn set_gain(&self, gain: f32) {
        self.gain.set(gain);
    }

    pub fn is_lost(&self) -> bool {
        self.stream.is_lost()
    }
}
