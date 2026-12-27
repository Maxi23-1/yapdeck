//! What you hear in your own headphones: sounds, and your own voice if you ask for it.

use crate::{
    devices::{self, Direction, OpenStream},
    outlet::{LiveFeed, Outlet, Voice},
    resample::Resampler,
    soft_clip, Limiter, Meters, RATE,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// An unused output stream is closed after this long, so an idle app costs nothing.
const LINGER: Duration = Duration::from_secs(45);
const RETRY: Duration = Duration::from_secs(2);

enum Message {
    Voice(Voice),
    /// Your own voice, already at 48 kHz.
    Own(Option<Consumer<f32>>, u32),
}

pub struct Monitor {
    device: Option<String>,
    stream: Option<OpenStream>,
    inbox: Option<Producer<Message>>,
    retired: Option<Consumer<Voice>>,
    meters: Arc<Meters>,
    last_used: Instant,
    last_failure: Option<Instant>,
}

impl Monitor {
    pub fn new(meters: Arc<Meters>) -> Self {
        Self {
            device: None,
            stream: None,
            inbox: None,
            retired: None,
            meters,
            last_used: Instant::now(),
            last_failure: None,
        }
    }

    pub fn set_device(&mut self, device: Option<String>) {
        if device != self.device {
            self.device = device;
            self.close();
            self.last_failure = None;
        }
    }

    pub fn play(&mut self, voice: Voice) -> bool {
        self.send(Message::Voice(voice))
    }

    pub fn hear_own_voice(&mut self, ring: Option<Consumer<f32>>, rate: u32) {
        if ring.is_some() || self.stream.is_some() {
            self.send(Message::Own(ring, rate));
        }
    }

    pub fn is_open(&self) -> bool {
        self.stream.is_some()
    }

    /// Regular upkeep. Returns false when the device disappeared under a running sound.
    pub fn tend(&mut self, in_use: bool) -> bool {
        if let Some(retired) = &mut self.retired {
            while retired.pop().is_ok() {}
        }
        if in_use {
            self.last_used = Instant::now();
        }
        let lost = self.stream.as_ref().is_some_and(OpenStream::is_lost);
        if lost || self.last_used.elapsed() > LINGER {
            self.close();
        }
        !lost
    }

    fn close(&mut self) {
        self.stream = None;
        self.inbox = None;
        self.retired = None;
    }

    fn send(&mut self, message: Message) -> bool {
        self.last_used = Instant::now();
        if self.stream.is_none() && !self.open() {
            return false;
        }
        self.inbox
            .as_mut()
            .is_some_and(|inbox| inbox.push(message).is_ok())
    }

    fn open(&mut self) -> bool {
        if self.last_failure.is_some_and(|at| at.elapsed() < RETRY) {
            return false;
        }
        // A device that was unplugged falls back to whatever the system uses now.
        let device = devices::find(self.device.as_deref(), Direction::Output)
            .or_else(|| devices::find(None, Direction::Output));
        let (inbox_tx, inbox_rx) = RingBuffer::new(64);
        let (retired_tx, retired_rx) = RingBuffer::new(64);
        let meters = self.meters.clone();
        let opened = device.and_then(|device| {
            devices::open_output(&device, |rate| mixer(rate, inbox_rx, retired_tx, meters)).ok()
        });
        self.last_failure = opened.is_none().then(Instant::now);
        self.stream = opened;
        self.inbox = Some(inbox_tx);
        self.retired = Some(retired_rx);
        self.stream.is_some()
    }
}

/// Builds the audio callback. Everything it needs is allocated here.
fn mixer(
    rate: u32,
    mut inbox: Consumer<Message>,
    mut retired: Producer<Voice>,
    meters: Arc<Meters>,
) -> impl FnMut(&mut [f32]) + Send + 'static {
    let mut outlet = Outlet::new();
    let mut own: Option<LiveFeed> = None;
    let mut resampler = (rate != RATE).then(|| Resampler::<2>::new(RATE as f64, rate as f64));
    let mut chunk = [0.0f32; 128];
    let mut position = chunk.len();
    let mut limiter = Limiter::new(rate);
    move |out| {
        while let Ok(message) = inbox.pop() {
            match message {
                Message::Voice(voice) => outlet.add(voice),
                Message::Own(ring, from) => {
                    own = ring.map(|ring| LiveFeed::new(ring, from, rate, 0.015))
                }
            }
        }
        let mut mix = |out: &mut [f32]| outlet.mix(out, |voice| drop(retired.push(voice)));
        match &mut resampler {
            None => mix(out),
            Some(resampler) => {
                for frame in out.as_chunks_mut::<2>().0 {
                    while resampler.hungry() {
                        if position == chunk.len() {
                            chunk.fill(0.0);
                            mix(&mut chunk);
                            position = 0;
                        }
                        resampler.push([chunk[position], chunk[position + 1]]);
                        position += 2;
                    }
                    frame.copy_from_slice(&resampler.pop());
                }
            }
        }
        if let Some(own) = &mut own {
            own.pull(out.len() / 2, |frame, [sample]| {
                out[frame * 2] += sample;
                out[frame * 2 + 1] += sample;
            });
        }
        limiter.stereo(out);
        let mut peak = 0.0f32;
        for sample in out.iter_mut() {
            *sample = soft_clip(*sample);
            peak = peak.max(sample.abs());
        }
        meters.monitor.raise(peak);
    }
}
