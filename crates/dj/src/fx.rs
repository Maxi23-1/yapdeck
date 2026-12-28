//! Effects that run in time with the song. An echo or a reverb rings on after it was switched off
//! or the fader was pulled down, which is half of the fun.

use crate::{Frame, BLOCK, RATE};
use serde::{Deserialize, Serialize};
use yapdeck_dsp::{Chain, EffectConfig};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Echo,
    Reverb,
    Flanger,
    Phaser,
    Crush,
    Gate,
}

pub const EFFECTS: [Effect; 6] = [
    Effect::Echo,
    Effect::Reverb,
    Effect::Flanger,
    Effect::Phaser,
    Effect::Crush,
    Effect::Gate,
];

/// Below this nobody hears an echo any more.
const FLOOR: f32 = 1e-4;
const LONGEST_ECHO: usize = RATE as usize * 3;

/// Bouncing repeats that lose their bass and highs on the way.
struct Echo {
    line: Vec<Frame>,
    at: usize,
    /// Glides, so that a change of tempo bends the repeats instead of breaking them.
    delay: f32,
    low: Frame,
    high: Frame,
    /// Frames since something went round that can be heard.
    quiet: usize,
}

impl Echo {
    fn new() -> Self {
        Self {
            line: vec![[0.0; 2]; LONGEST_ECHO],
            at: 0,
            delay: RATE / 2.0,
            low: [0.0; 2],
            high: [0.0; 2],
            quiet: LONGEST_ECHO,
        }
    }

    fn process(&mut self, input: &[Frame], out: &mut [Frame], delay: f32, feedback: f32) {
        let delay = delay.clamp(64.0, LONGEST_ECHO as f32 - 4.0);
        if self.is_silent() {
            self.delay = delay;
        }
        for (input, out) in input.iter().zip(out) {
            self.delay += (delay - self.delay) * 0.0004;
            let whole = self.delay as usize;
            let t = self.delay - whole as f32;
            let read = |back: usize| self.line[(self.at + LONGEST_ECHO - back) % LONGEST_ECHO];
            let (a, b) = (read(whole), read(whole + 1));
            let heard = [0, 1].map(|side| a[side] + (b[side] - a[side]) * t);
            for side in 0..2 {
                self.low[side] += (heard[side] - self.low[side]) * 0.026;
                self.high[side] += (heard[side] - self.low[side] - self.high[side]) * 0.42;
            }
            // Every repeat changes sides a little.
            let [left, right] = self.high;
            let back = [left * 0.35 + right * 0.65, right * 0.35 + left * 0.65];
            let next = [0, 1].map(|side| soft(input[side] + back[side] * feedback));
            let audible = next[0].abs().max(next[1].abs()) > FLOOR;
            self.quiet = if audible { 0 } else { self.quiet + 1 };
            self.line[self.at] = next;
            self.at = (self.at + 1) % LONGEST_ECHO;
            out[0] += left;
            out[1] += right;
        }
    }

    fn is_silent(&self) -> bool {
        // What is still in the line may not have come round yet.
        self.quiet > self.delay as usize + 64
    }
}

fn soft(x: f32) -> f32 {
    if x.abs() < 0.9 {
        x
    } else {
        (0.9 + 0.3 * ((x.abs() - 0.9) / 0.3).tanh()).copysign(x)
    }
}

/// Runs a pair of chains, one for each ear.
pub struct Pair {
    chains: [Chain; 2],
    side: Vec<f32>,
}

impl Pair {
    pub fn new(config: &[EffectConfig]) -> Self {
        Self {
            chains: Chain::stereo(RATE, config),
            side: Vec::with_capacity(BLOCK),
        }
    }

    /// Frames by which it answers late.
    pub fn latency(&self) -> usize {
        self.chains[0].latency()
    }

    pub fn set(&mut self, effect: usize, param: &str, value: f32) {
        for chain in &mut self.chains {
            chain.set_param(effect, param, value);
        }
    }

    fn enable(&mut self, effect: usize, on: bool) {
        for chain in &mut self.chains {
            chain.set_enabled(effect, on);
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        for (at, chain) in self.chains.iter_mut().enumerate() {
            self.side.clear();
            self.side.extend(audio.iter().map(|frame| frame[at]));
            chain.process(&mut self.side);
            for (frame, sample) in audio.iter_mut().zip(&self.side) {
                frame[at] = *sample;
            }
        }
    }
}

pub fn config(kind: &str, enabled: bool, params: &[(&str, f32)]) -> EffectConfig {
    EffectConfig {
        kind: kind.into(),
        enabled,
        params: params
            .iter()
            .map(|(id, value)| ((*id).into(), *value))
            .collect(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Knob {
    on: bool,
    /// 0 to 1.
    amount: f32,
}

/// All effects of one deck.
pub struct Rack {
    knobs: [Knob; EFFECTS.len()],
    /// Length of an echo, or of one opening of the gate, in beats.
    pub beats: f32,
    /// What whoever helps to mix sends into the echo and into the reverb, whatever the knobs say.
    pub throw: f32,
    pub wash: f32,
    /// Length of the echo that rings right now, in beats.
    length: f32,
    echo: Echo,
    /// Share of the sound that goes into the echo and into the reverb.
    sends: [f32; 2],
    room: Pair,
    room_level: f32,
    inserts: Pair,
    /// Blocks for which the inserts still have to run after the last one was switched off.
    fading: usize,
    gate: f32,
    depth: f32,
    send: Vec<Frame>,
}

/// The inserts, in the order of their chain.
const INSERTS: [Effect; 3] = [Effect::Flanger, Effect::Phaser, Effect::Crush];

impl Rack {
    pub fn new() -> Self {
        Self {
            knobs: [Knob {
                on: false,
                amount: 0.5,
            }; EFFECTS.len()],
            beats: 0.75,
            throw: 0.0,
            wash: 0.0,
            length: 0.75,
            echo: Echo::new(),
            sends: [0.0; 2],
            room: Pair::new(&[config(
                "reverb",
                true,
                &[
                    ("size", 80.0),
                    ("decay", 4.5),
                    ("damping", 6500.0),
                    ("mix", 100.0),
                ],
            )]),
            room_level: 0.0,
            inserts: Pair::new(&[
                config("flanger", false, &[("feedback", 70.0), ("mix", 50.0)]),
                config(
                    "phaser",
                    false,
                    &[("feedback", 62.0), ("depth", 90.0), ("mix", 55.0)],
                ),
                config("crusher", false, &[("bits", 7.0), ("rate", 7000.0)]),
            ]),
            fading: 0,
            gate: 1.0,
            depth: 0.0,
            send: Vec::with_capacity(BLOCK),
        }
    }

    pub fn is_on(&self, effect: Effect) -> bool {
        self.knobs[effect as usize].on
    }

    pub fn amount(&self, effect: Effect) -> f32 {
        self.knobs[effect as usize].amount
    }

    pub fn set(&mut self, effect: Effect, on: Option<bool>, amount: Option<f32>) {
        let knob = &mut self.knobs[effect as usize];
        knob.on = on.unwrap_or(knob.on);
        knob.amount = amount.unwrap_or(knob.amount).clamp(0.0, 1.0);
        let Knob { on, amount } = *knob;
        let Some(at) = INSERTS.iter().position(|insert| *insert == effect) else {
            return;
        };
        self.inserts.enable(at, on);
        match effect {
            Effect::Flanger => {
                self.inserts.set(at, "depth", 1.5 + amount * 6.5);
                self.inserts.set(at, "feedback", 45.0 + amount * 45.0);
            }
            Effect::Phaser => self.inserts.set(at, "feedback", 30.0 + amount * 55.0),
            _ => {
                self.inserts.set(at, "bits", 12.0 - amount * 8.5);
                self.inserts
                    .set(at, "rate", 24_000.0 * 0.085f32.powf(amount));
            }
        }
    }

    pub fn off(&mut self) {
        for effect in EFFECTS {
            self.set(effect, Some(false), None);
        }
    }

    /// Those that change the sound itself. `beat` is where in the song it is, `pace` beats a second.
    pub fn insert(&mut self, audio: &mut [Frame], beat: f64, pace: f64) {
        let any = INSERTS.iter().any(|effect| self.is_on(*effect));
        if any {
            self.fading = 40;
            // One sweep takes four bars, whatever the tempo.
            let hertz = (pace / 16.0) as f32;
            self.inserts.set(0, "rate", hertz);
            self.inserts.set(1, "rate", hertz * 2.0);
        }
        if self.fading > 0 {
            self.fading -= 1;
            self.inserts.process(audio);
        }

        let wanted = if self.is_on(Effect::Gate) {
            0.4 + 0.6 * self.amount(Effect::Gate)
        } else {
            0.0
        };
        if wanted == 0.0 && self.depth < 1e-3 {
            (self.depth, self.gate) = (0.0, 1.0);
            return;
        }
        let period = f64::from(self.beats.clamp(0.125, 1.0)).min(0.5);
        let step = pace / f64::from(RATE);
        for (n, frame) in audio.iter_mut().enumerate() {
            self.depth += (wanted - self.depth) * 0.002;
            let turn = ((beat + step * n as f64) / period).rem_euclid(1.0);
            let open = if turn < 0.55 { 1.0 } else { 0.0 };
            self.gate += (open - self.gate) * 0.012;
            let gain = 1.0 - self.depth * (1.0 - self.gate);
            *frame = frame.map(|sample| sample * gain);
        }
    }

    /// Those that ring on. Adds their sound to `out`. `dry` is what they are fed with.
    pub fn ring(&mut self, dry: &[Frame], out: &mut [Frame], pace: f64) {
        for (at, effect) in [Effect::Echo, Effect::Reverb].into_iter().enumerate() {
            let knob = match (self.is_on(effect), at) {
                (false, _) => 0.0,
                (true, 0) => 0.45 + 0.5 * self.amount(effect),
                (true, _) => 0.25 + 0.75 * self.amount(effect),
            };
            let wanted = knob.max(if at == 0 { self.throw } else { self.wash });
            let from = self.sends[at];
            self.sends[at] = wanted;
            let ringing = if at == 0 {
                !self.echo.is_silent()
            } else {
                self.room_level > FLOOR
            };
            if from == 0.0 && wanted == 0.0 && !ringing {
                continue;
            }
            let step = (wanted - from) / dry.len() as f32;
            self.send.clear();
            self.send.extend(dry.iter().enumerate().map(|(n, frame)| {
                let gain = from + step * n as f32;
                frame.map(|sample| sample * gain)
            }));
            if at == 0 {
                if knob > 0.0 {
                    self.length = self.beats;
                } else if self.throw > 0.0 {
                    self.length = 0.75;
                }
                let delay = f64::from(self.length) / pace * f64::from(RATE);
                let feedback = 0.5 + 0.38 * self.amount(effect);
                self.echo.process(&self.send, out, delay as f32, feedback);
            } else {
                self.room.process(&mut self.send);
                let mut peak = 0.0f32;
                for (out, wet) in out.iter_mut().zip(&self.send) {
                    peak = peak.max(wet[0].abs()).max(wet[1].abs());
                    out[0] += wet[0];
                    out[1] += wet[1];
                }
                // The first reflections take a moment to arrive.
                let fed = if wanted > 0.0 { 0.5 } else { 0.0 };
                self.room_level = peak.max(self.room_level * 0.995).max(fed);
            }
        }
    }

    pub fn is_ringing(&self) -> bool {
        !self.echo.is_silent() || self.room_level > FLOOR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_echo_rings_on_in_time_and_then_ends() {
        let mut rack = Rack::new();
        rack.set(Effect::Echo, Some(true), Some(0.2));
        rack.beats = 1.0;
        let mut heard = Vec::new();
        for block in 0..4000 {
            let mut dry = [[0.0f32; 2]; BLOCK];
            // It takes one block to open.
            if block == 1 {
                dry[0] = [0.8; 2];
            }
            if block == 2 {
                rack.set(Effect::Echo, Some(false), None);
            }
            let mut out = [[0.0f32; 2]; BLOCK];
            rack.ring(&dry, &mut out, 2.0);
            heard.extend(out.map(|frame| frame[0].abs() + frame[1].abs()));
        }
        // Two beats a second: a repeat every half second.
        for repeat in [1, 2, 3] {
            let at = BLOCK + repeat * 24_000;
            let near = heard[at - 200..at + 400]
                .iter()
                .fold(0.0f32, |a, b| a.max(*b));
            let between = heard[at + 6000..at + 18_000]
                .iter()
                .fold(0.0f32, |a, b| a.max(*b));
            assert!(
                near > 0.004 && near > between * 5.0,
                "{repeat}: {near} {between}"
            );
        }
        assert!(!rack.is_ringing());
    }

    #[test]
    fn the_gate_opens_on_the_beat() {
        let mut rack = Rack::new();
        rack.beats = 0.5;
        rack.set(Effect::Gate, Some(true), Some(1.0));
        let mut heard = Vec::new();
        for block in 0..750 {
            let mut audio = [[1.0f32; 2]; BLOCK];
            rack.insert(&mut audio, (block * BLOCK) as f64 / 24_000.0, 2.0);
            heard.extend(audio.map(|frame| frame[0]));
        }
        // Settled: open in the first half of every half beat, closed in the second.
        assert!(heard[84_000 + 3000] > 0.95, "{}", heard[87_000]);
        assert!(heard[84_000 + 10_000] < 0.05, "{}", heard[94_000]);
    }

    #[test]
    fn everything_off_changes_nothing() {
        let mut rack = Rack::new();
        let mut audio = [[0.3, -0.2]; BLOCK];
        rack.insert(&mut audio, 0.0, 2.0);
        let mut out = audio;
        rack.ring(&audio, &mut out, 2.0);
        assert_eq!(out, [[0.3, -0.2]; BLOCK]);
        assert!(!rack.is_ringing());
    }
}
