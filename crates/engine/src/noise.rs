//! Takes background noise out of your voice, with a choice of three open-source technologies.
//!
//! They all work on 10 ms of audio at 48 kHz; [`NoiseFilter`] adapts them to any microphone.

use crate::{resample::Resampler, RATE};
use deep_filter_rt::tract::DfTract;
use ndarray::{Array2, ArrayView2};
use nnnoiseless::DenoiseState;
use sonora::{
    config::{
        HighPassFilter, MaxProcessingRate, NoiseSuppression, NoiseSuppressionLevel, Pipeline,
    },
    AudioProcessing, Config, StreamConfig,
};
use std::collections::VecDeque;

const FRAME: usize = RATE as usize / 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseMode {
    /// The noise suppressor of WebRTC, which browsers use in calls. For steady noise such as fans.
    Light,
    /// RNNoise, a small neural network that knows what voices sound like.
    Balanced,
    /// DeepFilterNet 3, a larger one that also removes keyboards, dogs and other people.
    Strong,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseSettings {
    /// `None` leaves the microphone alone.
    pub mode: Option<NoiseMode>,
    /// How much of the noise goes, from 0 to 1. Less sounds more natural.
    pub strength: f32,
    /// Complete silence while nobody talks.
    pub quiet_pauses: bool,
}

impl Default for NoiseSettings {
    fn default() -> Self {
        Self {
            mode: None,
            strength: 1.0,
            quiet_pauses: false,
        }
    }
}

trait Cleaner: Send {
    /// How far the output lags behind the input, in samples.
    fn delay(&self) -> usize;
    fn set_strength(&mut self, strength: f32);
    /// Cleans one frame in place. True if somebody is talking.
    fn clean(&mut self, frame: &mut [f32; FRAME]) -> bool;
}

/// What is left of the noise, as a gain, for a strength from 0 to 1.
fn noise_floor(strength: f32) -> f32 {
    if strength >= 1.0 {
        0.0
    } else {
        10f32.powf(-(6.0 + 34.0 * strength) / 20.0)
    }
}

fn rms(frame: &[f32]) -> f32 {
    (frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32).sqrt()
}

struct Light {
    processor: AudioProcessing,
    level: NoiseSuppressionLevel,
}

impl Light {
    /// About -52 dB: quieter than anyone talks.
    const SPEECH: f32 = 0.0025;

    fn new() -> Self {
        let level = NoiseSuppressionLevel::VeryHigh;
        Self {
            processor: AudioProcessing::builder()
                .config(Self::config(level))
                .capture_config(StreamConfig::new(RATE, 1))
                .build(),
            level,
        }
    }

    fn config(level: NoiseSuppressionLevel) -> Config {
        Config {
            pipeline: Pipeline {
                maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
                ..Pipeline::default()
            },
            high_pass_filter: Some(HighPassFilter::default()),
            noise_suppression: Some(NoiseSuppression {
                level,
                ..NoiseSuppression::default()
            }),
            ..Config::default()
        }
    }

    /// The gain that steady noise ends up with.
    fn floor(&self) -> f32 {
        match self.level {
            NoiseSuppressionLevel::Low => 0.5,
            NoiseSuppressionLevel::Moderate => 0.25,
            NoiseSuppressionLevel::High => 0.126,
            NoiseSuppressionLevel::VeryHigh => 0.089,
        }
    }
}

impl Cleaner for Light {
    fn delay(&self) -> usize {
        // 6 ms inside the suppressor and half a millisecond each way for splitting into bands.
        FRAME * 7 / 10
    }

    fn set_strength(&mut self, strength: f32) {
        let level = match strength {
            s if s < 0.3 => NoiseSuppressionLevel::Low,
            s if s < 0.6 => NoiseSuppressionLevel::Moderate,
            s if s < 0.9 => NoiseSuppressionLevel::High,
            _ => NoiseSuppressionLevel::VeryHigh,
        };
        if level != self.level {
            self.level = level;
            self.processor.apply_config(Self::config(level));
        }
    }

    fn clean(&mut self, frame: &mut [f32; FRAME]) -> bool {
        let noisy = *frame;
        // Fails only for a wrong frame size.
        let _ = self
            .processor
            .process_capture_f32(&[&noisy], &mut [&mut frame[..]]);
        let left = rms(frame);
        left > Self::SPEECH && left > rms(&noisy) * self.floor().sqrt()
    }
}

struct Balanced {
    network: Box<DenoiseState<'static>>,
    /// The frame before, which is the one the network answers with.
    last: [f32; FRAME],
    floor: f32,
}

impl Balanced {
    const SPEECH: f32 = 0.25;
    /// The network works on 16-bit sample values.
    const SCALE: f32 = 32_768.0;

    fn new() -> Self {
        Self {
            network: DenoiseState::new(),
            last: [0.0; FRAME],
            floor: 0.0,
        }
    }
}

impl Cleaner for Balanced {
    fn delay(&self) -> usize {
        FRAME
    }

    fn set_strength(&mut self, strength: f32) {
        self.floor = noise_floor(strength);
    }

    fn clean(&mut self, frame: &mut [f32; FRAME]) -> bool {
        let input = frame.map(|x| x * Self::SCALE);
        let mut clean = [0.0; FRAME];
        let speech = self.network.process_frame(&mut clean, &input);
        let noisy = std::mem::replace(&mut self.last, *frame);
        for ((out, clean), noisy) in frame.iter_mut().zip(clean).zip(noisy) {
            *out = clean / Self::SCALE * (1.0 - self.floor) + noisy * self.floor;
        }
        speech > Self::SPEECH
    }
}

struct Strong {
    model: DfTract,
    clean: Array2<f32>,
}

impl Strong {
    /// Signal to noise ratio, in dB, from which there is a voice. The model answers from -15 to 35.
    const SPEECH: f32 = 0.0;

    fn new() -> Self {
        let model = DfTract::default();
        debug_assert_eq!((model.sr, model.hop_size), (RATE as usize, FRAME));
        Self {
            model,
            clean: Array2::zeros((1, FRAME)),
        }
    }
}

impl Cleaner for Strong {
    fn delay(&self) -> usize {
        self.model.delay()
    }

    fn set_strength(&mut self, strength: f32) {
        let floor = noise_floor(strength);
        self.model
            .set_atten_lim((-20.0 * floor.max(1e-5).log10()).min(100.0));
    }

    fn clean(&mut self, frame: &mut [f32; FRAME]) -> bool {
        let Ok(noisy) = ArrayView2::from_shape((1, FRAME), &frame[..]) else {
            return true;
        };
        let Ok(ratio) = self.model.process(noisy, self.clean.view_mut()) else {
            return true;
        };
        for (out, clean) in frame.iter_mut().zip(&self.clean) {
            *out = *clean;
        }
        ratio > Self::SPEECH
    }
}

/// Closes the microphone while nobody talks. Opens within one frame, so no word loses its start.
struct Pauses {
    hold: u32,
    level: f32,
}

impl Pauses {
    /// Frames to stay open after the last word.
    const HOLD: u32 = 30;
    const CLOSING: f32 = 0.85;

    fn apply(&mut self, talking: bool, frame: &mut [f32; FRAME]) {
        self.hold = if talking {
            Self::HOLD
        } else {
            self.hold.saturating_sub(1)
        };
        let from = self.level;
        self.level = match self.hold {
            0 if from < 0.001 => 0.0,
            0 => from * Self::CLOSING,
            _ => 1.0,
        };
        for (n, sample) in frame.iter_mut().enumerate() {
            *sample *= from + (self.level - from) * n as f32 / FRAME as f32;
        }
    }
}

pub struct NoiseFilter {
    mode: NoiseMode,
    cleaner: Box<dyn Cleaner>,
    strength: f32,
    pauses: Pauses,
    rate: u32,
    /// To 48 kHz and back, for microphones that run at another rate.
    converters: Option<(Resampler<1>, Resampler<1>)>,
    frame: [f32; FRAME],
    filled: usize,
    ready: VecDeque<f32>,
    /// Samples until the first cleaned audio comes out.
    wait: usize,
    /// Goes from the plain to the cleaned microphone when the filter starts.
    fade: f32,
}

impl NoiseFilter {
    /// Takes a good part of a second for [`NoiseMode::Strong`]: call it off the audio thread.
    pub fn new(mode: NoiseMode) -> Self {
        let cleaner: Box<dyn Cleaner> = match mode {
            NoiseMode::Light => Box::new(Light::new()),
            NoiseMode::Balanced => Box::new(Balanced::new()),
            NoiseMode::Strong => Box::new(Strong::new()),
        };
        let mut filter = Self {
            mode,
            cleaner,
            strength: 1.0,
            pauses: Pauses {
                hold: Pauses::HOLD,
                level: 1.0,
            },
            rate: 0,
            converters: None,
            frame: [0.0; FRAME],
            filled: 0,
            ready: VecDeque::new(),
            wait: 0,
            fade: 0.0,
        };
        filter.set_rate(RATE);
        filter
    }

    pub fn mode(&self) -> NoiseMode {
        self.mode
    }

    pub fn set_rate(&mut self, rate: u32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        let (near, far) = (rate as f64, RATE as f64);
        self.converters =
            (rate != RATE).then(|| (Resampler::new(near, far), Resampler::new(far, near)));
        self.filled = 0;
        self.ready.clear();
        self.ready.resize(self.headroom(), 0.0);
        self.wait = self.latency();
        self.fade = 0.0;
    }

    /// Audio kept ready, so that there is always some while the next frame fills up.
    fn headroom(&self) -> usize {
        let frame = FRAME * self.rate as usize / RATE as usize;
        frame + if self.converters.is_some() { 4 } else { 0 }
    }

    /// Delay in samples at the microphone's rate.
    pub fn latency(&self) -> usize {
        let ratio = self.rate as f32 / RATE as f32;
        let conversion = if self.converters.is_some() {
            16.0 * (1.0 + ratio)
        } else {
            0.0
        };
        self.headroom() + (self.cleaner.delay() as f32 * ratio + conversion) as usize
    }

    pub fn process(&mut self, block: &mut [f32], settings: &NoiseSettings) {
        let _flush = yapdeck_dsp::flush_denormals();
        if settings.strength != self.strength {
            self.strength = settings.strength;
            self.cleaner.set_strength(settings.strength);
        }
        let step = 1.0 / (0.04 * self.rate as f32);
        for sample in block {
            let plain = if sample.is_finite() { *sample } else { 0.0 };
            match &mut self.converters {
                None => self.take(plain, settings.quiet_pauses),
                Some((to, _)) => {
                    // Enough for a microphone at 8 kHz, the slowest there is.
                    let mut converted = [0.0; 8];
                    let mut count = 0;
                    to.push([plain]);
                    while !to.hungry() && count < converted.len() {
                        converted[count] = to.pop()[0];
                        count += 1;
                    }
                    for sample in &converted[..count] {
                        self.take(*sample, settings.quiet_pauses);
                    }
                }
            }
            let clean = self.ready.pop_front().unwrap_or(0.0);
            if self.wait > 0 {
                self.wait -= 1;
            } else if self.fade < 1.0 {
                self.fade = (self.fade + step).min(1.0);
            }
            *sample = plain + (clean - plain) * self.fade;
        }
    }

    /// One sample at 48 kHz.
    fn take(&mut self, sample: f32, quiet_pauses: bool) {
        self.frame[self.filled] = sample.clamp(-1.0, 1.0);
        self.filled += 1;
        if self.filled < FRAME {
            return;
        }
        self.filled = 0;
        let talking = self.cleaner.clean(&mut self.frame);
        self.pauses.apply(talking || !quiet_pauses, &mut self.frame);
        match &mut self.converters {
            None => self.ready.extend(self.frame),
            Some((_, back)) => {
                for sample in self.frame {
                    back.push([sample]);
                    while !back.hungry() {
                        self.ready.push_back(back.pop()[0]);
                    }
                }
            }
        }
    }
}
