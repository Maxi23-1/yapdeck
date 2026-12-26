//! The per-block decision of what leaves the microphone. No Windows types, so it can be tested.

use std::sync::atomic::Ordering::Relaxed;
use yapdeck_bus::{Mode, Slot};

/// Time constant of every gain change, long enough to hide the step.
const FADE_SECONDS: f32 = 0.004;
/// Consecutive blocks without app audio before the plain microphone comes back.
const STARVED_BLOCKS: u32 = 25;
/// Consecutive blocks with too much queued audio before the extra delay is dropped.
const LAGGING_BLOCKS: u32 = 50;

pub struct Mixer {
    channels: usize,
    smoothing: f32,
    /// Level of the untouched microphone.
    dry: f32,
    /// Level of the app's audio.
    wet: f32,
    /// The app has delivered audio since the mode was switched on.
    primed: bool,
    starved: u32,
    lagging: u32,
    /// Last sample received, faded out when the audio stops short so it never ends in a click.
    tail: f32,
    app_audio: Box<[f32]>,
}

impl Mixer {
    pub fn new(sample_rate: f32, channels: usize, max_frames: usize) -> Self {
        Self {
            channels: channels.max(1),
            smoothing: 1.0 - (-1.0 / (FADE_SECONDS * sample_rate.max(8000.0))).exp(),
            dry: 1.0,
            wet: 0.0,
            primed: false,
            starved: 0,
            lagging: 0,
            tail: 0.0,
            app_audio: vec![0.0; max_frames].into_boxed_slice(),
        }
    }

    /// Processes interleaved microphone audio in place. Returns whether `samples` was changed.
    pub fn process(&mut self, slot: &Slot, app_alive: bool, samples: &mut [f32]) -> bool {
        let channels = self.channels;
        let frames = (samples.len() / channels).min(self.app_audio.len());
        let scale = 1.0 / channels as f32;
        slot.mic.push(
            samples
                .chunks_exact(channels)
                .take(frames)
                .map(|frame| frame.iter().sum::<f32>() * scale),
        );

        let mode = if app_alive { slot.mode() } else { Mode::Pass };
        self.receive(slot, mode, frames);

        let mic_gain = f32::from_bits(slot.mic_gain.load(Relaxed)).clamp(0.0, 4.0);
        let (dry, wet) = match mode {
            Mode::Pass => (1.0, 0.0),
            Mode::Mix => (mic_gain, 1.0),
            Mode::Replace if self.primed => (0.0, 1.0),
            Mode::Replace => (1.0, 0.0),
        };
        if self.settled(dry, wet) && dry == 1.0 && wet == 0.0 {
            return false;
        }

        for (frame, app) in samples
            .chunks_exact_mut(channels)
            .zip(&self.app_audio[..frames])
        {
            self.dry += (dry - self.dry) * self.smoothing;
            self.wet += (wet - self.wet) * self.smoothing;
            let app = app * self.wet;
            for sample in frame {
                *sample = soft_clip(*sample * self.dry + app);
            }
        }
        if self.settled(dry, wet) {
            (self.dry, self.wet) = (dry, wet);
        }
        true
    }

    fn settled(&self, dry: f32, wet: f32) -> bool {
        (self.dry - dry).abs() < 1e-4 && (self.wet - wet).abs() < 1e-4
    }

    /// Takes one block from the app, or silence if it has not arrived in time.
    fn receive(&mut self, slot: &Slot, mode: Mode, frames: usize) {
        let block = &mut self.app_audio[..frames];
        if mode == Mode::Pass {
            slot.mix.trim(0);
            fade_out(&mut self.tail, block);
            self.primed = false;
            return;
        }
        if slot.mix.pop(block) {
            self.primed = true;
            self.starved = 0;
            self.tail = block.last().copied().unwrap_or(0.0);
        } else {
            fade_out(&mut self.tail, block);
            if self.primed {
                slot.underruns.fetch_add(1, Relaxed);
                self.starved += 1;
                self.primed = self.starved < STARVED_BLOCKS;
            }
        }
        // After a hiccup the queue stays longer than needed, which the speaker hears as delay.
        if slot.mix.available() > frames * 2 {
            self.lagging += 1;
            if self.lagging > LAGGING_BLOCKS {
                slot.mix.trim(frames);
                self.lagging = 0;
            }
        } else {
            self.lagging = 0;
        }
    }
}

fn fade_out(tail: &mut f32, block: &mut [f32]) {
    for sample in block {
        *tail *= 0.985;
        *sample = *tail;
    }
    if tail.abs() < 1e-5 {
        *tail = 0.0;
    }
}

/// Transparent up to 0.8, then bends towards 1.0 instead of clipping.
fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let size = x.abs();
    if size <= KNEE {
        return x;
    }
    let over = (size - KNEE) / (1.0 - KNEE);
    (KNEE + (1.0 - KNEE) * (over / (1.0 + over))).copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yapdeck_bus::Bus;

    const BLOCK: usize = 480;

    fn bus() -> Box<Bus> {
        unsafe { Box::<Bus>::new_zeroed().assume_init() }
    }

    fn run(mixer: &mut Mixer, slot: &Slot, alive: bool, level: f32) -> Vec<f32> {
        let mut block = vec![level; BLOCK * 2];
        mixer.process(slot, alive, &mut block);
        block
    }

    fn feed(slot: &Slot, level: f32) {
        slot.mix.push(std::iter::repeat_n(level, BLOCK));
    }

    #[test]
    fn untouched_without_the_app() {
        let bus = bus();
        let slot = &bus.slots[0];
        slot.set_mode(Mode::Replace, 1.0);
        let mut mixer = Mixer::new(48000.0, 2, BLOCK);
        assert_eq!(run(&mut mixer, slot, false, 0.3), vec![0.3; BLOCK * 2]);
        assert_eq!(slot.mic.available(), BLOCK);
    }

    #[test]
    fn mix_adds_sounds_and_keeps_the_voice() {
        let bus = bus();
        let slot = &bus.slots[0];
        slot.set_mode(Mode::Mix, 1.0);
        let mut mixer = Mixer::new(48000.0, 2, BLOCK);
        for _ in 0..20 {
            feed(slot, 0.25);
            run(&mut mixer, slot, true, 0.1);
        }
        feed(slot, 0.25);
        let out = run(&mut mixer, slot, true, 0.1);
        assert!(out.iter().all(|s| (s - 0.35).abs() < 1e-3));
        // Nothing queued: the sound fades out within the block and the voice goes on alone.
        run(&mut mixer, slot, true, 0.1);
        let out = run(&mut mixer, slot, true, 0.1);
        assert!(out.iter().all(|s| (s - 0.1).abs() < 1e-3));
    }

    #[test]
    fn replace_waits_for_audio_then_falls_back_when_the_app_dies() {
        let bus = bus();
        let slot = &bus.slots[0];
        slot.set_mode(Mode::Replace, 1.0);
        let mut mixer = Mixer::new(48000.0, 2, BLOCK);
        assert_eq!(run(&mut mixer, slot, true, 0.1)[0], 0.1);
        for _ in 0..20 {
            feed(slot, 0.5);
            run(&mut mixer, slot, true, 0.1);
        }
        feed(slot, 0.5);
        let out = run(&mut mixer, slot, true, 0.1);
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-3));

        let mut previous = 0.5;
        for _ in 0..10 {
            for sample in run(&mut mixer, slot, false, 0.1).chunks(2).map(|f| f[0]) {
                assert!(
                    (sample - previous).abs() < 0.01,
                    "step of {previous} to {sample}"
                );
                previous = sample;
            }
        }
        assert!((previous - 0.1).abs() < 1e-3);
    }

    #[test]
    fn extra_delay_after_a_hiccup_is_dropped() {
        let bus = bus();
        let slot = &bus.slots[0];
        slot.set_mode(Mode::Mix, 1.0);
        let mut mixer = Mixer::new(48000.0, 1, BLOCK);
        for _ in 0..5 {
            feed(slot, 0.1);
        }
        for _ in 0..LAGGING_BLOCKS + 5 {
            feed(slot, 0.1);
            run(&mut mixer, slot, true, 0.0);
        }
        assert!(slot.mix.available() <= BLOCK * 2);
    }
}
