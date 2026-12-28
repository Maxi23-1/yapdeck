//! Offline editing of sound files: trim, reverse, tempo, pitch, effects and fades.

mod resample;
mod stretch;

use serde::{Deserialize, Serialize};

use crate::effects::catalog;
use crate::primitives::{semitones_to_ratio, Limiter};
use crate::{Chain, EffectConfig, MAX_BLOCK};

/// Edits applied to a sound file, in this order: trim, reverse, speed and pitch, fades, effects.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ClipEdit {
    /// Seconds.
    pub start: f32,
    /// Seconds; `None` keeps everything up to the end.
    pub end: Option<f32>,
    /// Seconds of the result.
    pub fade_in: f32,
    /// Seconds of the result, before any reverb or echo tail.
    pub fade_out: f32,
    /// Tempo; the pitch does not change.
    pub speed: f32,
    /// Semitones; the length does not change.
    pub pitch: f32,
    pub reverse: bool,
    pub effects: Vec<EffectConfig>,
}

impl Default for ClipEdit {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: None,
            fade_in: 0.0,
            fade_out: 0.0,
            speed: 1.0,
            pitch: 0.0,
            reverse: false,
            effects: Vec::new(),
        }
    }
}

impl ClipEdit {
    /// Whether rendering would return the input unchanged.
    pub fn is_noop(&self) -> bool {
        self.start <= 0.0
            && self.end.is_none()
            && self.fade_in <= 0.0
            && self.fade_out <= 0.0
            && self.speed == 1.0
            && self.pitch == 0.0
            && !self.reverse
            && !self.effects.iter().any(|effect| effect.enabled)
    }
}

/// Longest reverb or echo tail added after the end of a clip.
const LONGEST_TAIL_S: f32 = 15.0;
/// Tails are cut once they stay below this level.
const TAIL_FLOOR: f32 = 5e-4;
const END_FADE_S: f32 = 0.01;

/// Renders an edited clip. Input and output are interleaved with the same channel count.
pub fn render_clip(input: &[f32], channels: usize, sample_rate: f32, edit: &ClipEdit) -> Vec<f32> {
    if channels == 0 || edit.is_noop() {
        return input.to_vec();
    }
    let frames = input.len() / channels;
    let to_frame = |seconds: f32| ((seconds.max(0.0) * sample_rate) as usize).min(frames);
    let start = to_frame(edit.start);
    let end = edit.end.map_or(frames, to_frame).max(start);
    let mut audio: Vec<Vec<f32>> = (0..channels)
        .map(|c| input[start * channels..end * channels].iter().skip(c).step_by(channels))
        .map(|samples| samples.copied().collect())
        .collect();
    if edit.reverse {
        audio.iter_mut().for_each(|channel| channel.reverse());
    }

    let speed = if edit.speed.is_finite() { edit.speed.clamp(0.1, 10.0) } else { 1.0 };
    let pitch = if edit.pitch.is_finite() { edit.pitch.clamp(-36.0, 36.0) } else { 0.0 };
    change_speed_and_pitch(&mut audio, sample_rate, speed, semitones_to_ratio(pitch));
    fade(&mut audio, edit.fade_in * sample_rate, edit.fade_out * sample_rate);
    if edit.effects.iter().any(|effect| effect.enabled) {
        apply_effects(&mut audio, sample_rate, &edit.effects);
    } else {
        limit(&mut audio, sample_rate);
    }

    let frames = audio[0].len();
    let mut output = Vec::with_capacity(frames * channels);
    for i in 0..frames {
        output.extend(audio.iter().map(|channel| channel[i]));
    }
    output
}

/// Changes tempo by `speed` and pitch by `ratio`. When both move together, as on a record player,
/// only the resampler runs.
fn change_speed_and_pitch(audio: &mut Vec<Vec<f32>>, sample_rate: f32, speed: f32, ratio: f32) {
    let target = (audio[0].len() as f32 / speed).round() as usize;
    let factor = ratio / speed;
    if (factor - 1.0).abs() > 0.002 {
        *audio = stretch::stretch(audio, sample_rate, factor);
    }
    if (ratio - 1.0).abs() > 1e-4 {
        for channel in audio.iter_mut() {
            *channel = resample::resample(channel, ratio);
        }
    }
    if factor != 1.0 || ratio != 1.0 {
        audio.iter_mut().for_each(|channel| channel.resize(target, 0.0));
    }
}

fn fade(audio: &mut [Vec<f32>], fade_in: f32, fade_out: f32) {
    let shape = |t: f32| t * t * (3.0 - 2.0 * t);
    for channel in audio {
        if fade_in >= 1.0 {
            for (i, x) in channel.iter_mut().take(fade_in as usize).enumerate() {
                *x *= shape(i as f32 / fade_in);
            }
        }
        if fade_out >= 1.0 {
            for (i, x) in channel.iter_mut().rev().take(fade_out as usize).enumerate() {
                *x *= shape(i as f32 / fade_out);
            }
        }
    }
}

fn apply_effects(audio: &mut [Vec<f32>], sample_rate: f32, effects: &[EffectConfig]) {
    let frames = audio[0].len();
    let tail = (tail_seconds(effects).min(LONGEST_TAIL_S) * sample_rate) as usize;
    let mono = audio.windows(2).all(|pair| pair[0] == pair[1]);
    let places = effects.iter().any(|effect| effect.enabled && effect.kind == "ambience");
    let widened = effects.iter().any(|effect| {
        effect.enabled && matches!(effect.kind.as_str(), "reverb" | "chorus" | "ambience")
    });
    for (index, channel) in audio.iter_mut().enumerate() {
        // Identical channels stay identical unless an effect is meant to spread them.
        let side = if mono && !widened { 0 } else { index % 2 };
        let mut chain = Chain::for_channel(sample_rate, effects, side);
        let latency = chain.latency();
        channel.resize(frames + tail + latency, 0.0);
        for block in channel.chunks_mut(MAX_BLOCK) {
            chain.process(block);
        }
        channel.drain(..latency);
    }
    if !places {
        let last_audible = audio
            .iter()
            .filter_map(|channel| channel.iter().rposition(|x| x.abs() > TAIL_FLOOR))
            .max()
            .unwrap_or(0);
        let keep = (last_audible + 1).max(frames);
        audio.iter_mut().for_each(|channel| channel.truncate(keep));
    }
    fade(audio, 0.0, END_FADE_S * sample_rate);
}

/// How long the chain keeps sounding after its input stops.
pub fn tail_seconds(effects: &[EffectConfig]) -> f32 {
    let parameter = |effect: &EffectConfig, id: &str| {
        let default = catalog()
            .iter()
            .filter(|spec| spec.kind == effect.kind)
            .flat_map(|spec| spec.params)
            .find(|param| param.id == id)
            .map_or(0.0, |param| param.default);
        effect.params.get(id).copied().unwrap_or(default)
    };
    let tail = |effect: &EffectConfig| match effect.kind.as_str() {
        "reverb" => parameter(effect, "decay") + 0.3,
        "echo" => {
            let feedback = (0.98 * parameter(effect, "feedback") / 100.0).clamp(0.05, 0.98);
            let repeats = 1.0 + 0.001f32.ln() / feedback.ln();
            parameter(effect, "time") / 1000.0 * repeats
        }
        "tempo" => parameter(effect, "wait") + 0.3,
        "resonator" | "backwards" | "stutter" | "tape" => 1.0,
        _ => 0.15,
    };
    effects.iter().filter(|effect| effect.enabled).map(tail).sum()
}

/// Stretching can push peaks over full scale; turn those down smoothly.
fn limit(audio: &mut [Vec<f32>], sample_rate: f32) {
    let peak = audio.iter().flatten().fold(0.0f32, |peak, x| peak.max(x.abs()));
    if peak > 1.0 {
        for channel in audio {
            Limiter::new(sample_rate, 1.0).process(channel);
        }
    }
}
