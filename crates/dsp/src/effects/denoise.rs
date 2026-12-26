use nnnoiseless::DenoiseState;

use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{DelayLine, Ramp, StreamResampler};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "denoise",
    name: "Noise suppression",
    about: "Removes fans, keyboards and room noise behind your voice.",
    group: "Voice",
    params: &[ParamSpec::percent("strength", "Strength", 100.0)],
};

const FRAME: usize = DenoiseState::FRAME_SIZE;
const NETWORK_RATE: f32 = 48_000.0;
/// Frames of history inside the network, rounded up.
const FLUSH_FRAMES: usize = 5;
/// The network works on 16-bit sample values.
const SCALE: f32 = 32_768.0;

/// The network lets some steady hiss through. While it is sure that nobody is talking, the output
/// is also turned down to this level.
const PAUSE_LEVEL: f32 = 0.1;
const TALKING: f32 = 0.25;
/// Frames of 10 ms to stay open after the last word.
const HOLD_FRAMES: u32 = 25;
const CLOSING_PER_FRAME: f32 = 0.88;

/// The network plus a gentle gate driven by its own voice detection.
struct Cleaner {
    state: Box<DenoiseState<'static>>,
    hold: u32,
    level: f32,
}

impl Cleaner {
    fn new() -> Self {
        Self { state: DenoiseState::new(), hold: HOLD_FRAMES, level: 1.0 }
    }

    fn process(&mut self, input: &[f32; FRAME]) -> [f32; FRAME] {
        let mut clean = [0.0; FRAME];
        let talking = self.state.process_frame(&mut clean, input);
        self.hold = if talking > TALKING { HOLD_FRAMES } else { self.hold.saturating_sub(1) };
        let from = self.level;
        self.level =
            if self.hold > 0 { 1.0 } else { (from * CLOSING_PER_FRAME).max(PAUSE_LEVEL) };
        for (i, x) in clean.iter_mut().enumerate() {
            let t = i as f32 / FRAME as f32;
            *x *= (from + (self.level - from) * t) / SCALE;
        }
        clean
    }

    /// The network cannot be reset without allocating; silence pushes the old audio out.
    fn reset(&mut self) {
        for _ in 0..FLUSH_FRAMES {
            self.state.process_frame(&mut [0.0; FRAME], &[0.0; FRAME]);
        }
        self.hold = HOLD_FRAMES;
        self.level = 1.0;
    }
}

struct Denoise {
    cleaner: Cleaner,
    /// Converters to and from 48 kHz, when the chain runs at another rate.
    converters: Option<(StreamResampler, StreamResampler)>,
    input: [f32; FRAME],
    filled: usize,
    output: Queue,
    dry: DelayLine,
    latency: usize,
    strength: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    warm_up();
    let rate = context.sample_rate;
    let native = (rate - NETWORK_RATE).abs() < 1.0;
    let frame = FRAME as f32 * rate / NETWORK_RATE;
    let queued = if native { FRAME } else { frame.ceil() as usize + 4 };
    let conversion = if native {
        0.0
    } else {
        StreamResampler::LATENCY as f32 * (1.0 + rate / NETWORK_RATE)
    };
    let latency = queued + (frame + conversion).round() as usize - 1;
    Box::new(Denoise {
        cleaner: Cleaner::new(),
        converters: (!native).then(|| {
            (StreamResampler::new(rate, NETWORK_RATE), StreamResampler::new(NETWORK_RATE, rate))
        }),
        input: [0.0; FRAME],
        filled: 0,
        output: Queue::new(queued, 2 * queued + 64),
        dry: DelayLine::new(latency),
        latency,
        strength: Ramp::new(1.0),
    })
}

/// The FFT behind the network builds its tables lazily, per thread.
pub(super) fn warm_up() {
    let mut out = [0.0; FRAME];
    DenoiseState::new().process_frame(&mut out, &[0.0; FRAME]);
}

impl Effect for Denoise {
    fn configure(&mut self, params: &[f32]) {
        self.strength.set(params[0] / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            self.dry.push(*x);
            match &mut self.converters {
                None => {
                    self.input[self.filled] = *x * SCALE;
                    self.filled += 1;
                    if self.filled == FRAME {
                        self.filled = 0;
                        let clean = self.cleaner.process(&self.input);
                        clean.iter().for_each(|&y| self.output.push(y));
                    }
                }
                Some((to_network, from_network)) => {
                    let (input, filled) = (&mut self.input, &mut self.filled);
                    let (cleaner, output) = (&mut self.cleaner, &mut self.output);
                    to_network.push(*x * SCALE, |v| {
                        input[*filled] = v;
                        *filled += 1;
                        if *filled == FRAME {
                            *filled = 0;
                            for y in cleaner.process(input) {
                                from_network.push(y, |v| output.push(v));
                            }
                        }
                    });
                }
            }
            let (dry, wet) = (self.dry.tap(self.latency), self.output.pop());
            *x = dry + (wet - dry) * self.strength.next();
        }
    }

    fn reset(&mut self) {
        self.cleaner.reset();
        if let Some((a, b)) = &mut self.converters {
            a.reset();
            b.reset();
        }
        self.filled = 0;
        self.output.reset();
        self.dry.clear();
        self.strength.finish();
    }

    fn latency(&self) -> usize {
        self.latency
    }
}

/// Fixed-size FIFO that starts with `initial` zeros.
struct Queue {
    buffer: Vec<f32>,
    initial: usize,
    read: usize,
    len: usize,
}

impl Queue {
    fn new(initial: usize, capacity: usize) -> Self {
        Self { buffer: vec![0.0; capacity], initial, read: 0, len: initial }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.read = 0;
        self.len = self.initial;
    }

    fn push(&mut self, x: f32) {
        let capacity = self.buffer.len();
        if self.len < capacity {
            self.buffer[(self.read + self.len) % capacity] = x;
            self.len += 1;
        }
    }

    fn pop(&mut self) -> f32 {
        if self.len == 0 {
            return 0.0;
        }
        let x = self.buffer[self.read];
        self.read = (self.read + 1) % self.buffer.len();
        self.len -= 1;
        x
    }
}
