//! What a mixing engineer does to each lane: makes the voice clear and even, and gives it room.

use crate::{
    plan::{Lane, LEVEL},
    study::db,
    tape::Reader,
    Frame, RATE,
};
use yapdeck_dsp::{Chain, EffectConfig, Filter, Shape};

/// Everything that moves is worked out again after this many frames.
const PIECE: usize = 32;
/// Frames in a step of an [`Envelope`].
pub const STEP: usize = 240;

fn ratio(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn pace(seconds: f32, frames: usize) -> f32 {
    1.0 - (-(frames as f32) / (seconds * RATE)).exp()
}

/// The same filter for both ears.
struct Both([Filter; 2]);

impl Both {
    fn new(shape: Shape, hertz: f32, q: f32, gain: f32) -> Self {
        Self([Filter::new(shape, RATE, hertz, q, gain); 2])
    }

    fn set(&mut self, shape: Shape, hertz: f32, q: f32, gain: f32) {
        for filter in &mut self.0 {
            filter.set(shape, RATE, hertz, q, gain);
        }
    }

    #[inline]
    fn next(&mut self, frame: Frame) -> Frame {
        [self.0[0].next(frame[0]), self.0[1].next(frame[1])]
    }
}

/// A steep cut at one end that can move, and that is not there when it has nothing to do.
struct Cut {
    shape: Shape,
    stages: [Both; 2],
    on: bool,
}

impl Cut {
    fn new(shape: Shape) -> Self {
        let stage = |q| Both::new(shape, 1000.0, q, 0.0);
        let [a, b] = Filter::BUTTERWORTH_4;
        Self {
            shape,
            stages: [stage(a), stage(b)],
            on: false,
        }
    }

    fn set(&mut self, hertz: f32) {
        self.on = if self.shape == Shape::HighPass {
            hertz > 20.5
        } else {
            hertz < 19_900.0
        };
        if self.on {
            for (stage, q) in self.stages.iter_mut().zip(Filter::BUTTERWORTH_4) {
                stage.set(self.shape, hertz, q, 0.0);
            }
        } else {
            self.stages
                .iter_mut()
                .flat_map(|stage| &mut stage.0)
                .for_each(Filter::reset);
        }
    }

    #[inline]
    fn next(&mut self, frame: Frame) -> Frame {
        if self.on {
            self.stages
                .iter_mut()
                .fold(frame, |frame, stage| stage.next(frame))
        } else {
            frame
        }
    }
}

/// Mean power of a lane in every [`STEP`], for those that have to make room for it.
#[derive(Clone, Default)]
pub struct Envelope {
    pub power: Vec<f32>,
    sum: f32,
    count: usize,
}

impl Envelope {
    fn push(&mut self, power: f32) {
        self.sum += power;
        self.count += 1;
        if self.count == STEP {
            self.power.push(self.sum / STEP as f32);
            (self.sum, self.count) = (0.0, 0);
        }
    }

    pub fn add(&mut self, other: &Envelope) {
        if self.power.len() < other.power.len() {
            self.power.resize(other.power.len(), 0.0);
        }
        self.power
            .iter_mut()
            .zip(&other.power)
            .for_each(|(sum, x)| *sum += x);
    }

    /// From nothing to all, quick to come and slow to go, and a moment ahead of the sound.
    pub fn follow(&self, low: f32, high: f32, come: f32, go: f32) -> Vec<f32> {
        let mut level = 0.0;
        let mut path: Vec<f32> = self
            .power
            .iter()
            .map(|power| {
                let wanted = ((db(*power) - low) / (high - low)).clamp(0.0, 1.0);
                let speed = pace(if wanted > level { come } else { go }, STEP);
                level += (wanted - level) * speed;
                level
            })
            .collect();
        if path.len() > 2 {
            path.rotate_left(2);
        }
        path
    }
}

/// Gain and cuts, which every lane has.
struct Moves<'a> {
    gain: Reader<'a>,
    low_cut: Reader<'a>,
    high_cut: Reader<'a>,
    level: f32,
    low: Cut,
    high: Cut,
}

impl<'a> Moves<'a> {
    fn new(lane: &'a Lane) -> Self {
        let mut gain = Reader::new(&lane.gain);
        Self {
            level: ratio(gain.value(0.0)),
            gain,
            low_cut: Reader::new(&lane.low_cut),
            high_cut: Reader::new(&lane.high_cut),
            low: Cut::new(Shape::HighPass),
            high: Cut::new(Shape::LowPass),
        }
    }

    fn process(&mut self, piece: &mut [Frame], beat: f64, next: f64) {
        self.low.set(self.low_cut.value(beat));
        self.high.set(self.high_cut.value(beat));
        let to = ratio(self.gain.value(next));
        let step = (to - self.level) / piece.len() as f32;
        for frame in piece {
            self.level += step;
            let level = self.level;
            *frame = self.high.next(self.low.next(frame.map(|x| x * level)));
        }
        self.level = to;
    }
}

/// Where a lane is, in frames and in beats.
struct Clock {
    at: usize,
    /// Beats in a frame.
    step: f64,
}

impl Clock {
    fn beats(&mut self, frames: usize) -> (f64, f64) {
        let from = self.at as f64 * self.step;
        self.at += frames;
        (from, self.at as f64 * self.step)
    }
}

/// The lane that carries the melody.
pub struct Voice<'a> {
    moves: Moves<'a>,
    clock: Clock,
    body: Both,
    presence: Both,
    hiss: Both,
    tame: Both,
    loud: f32,
    sharp: f32,
    held: f32,
    room: [Chain; 2],
    room_cut: Both,
    space: &'a (dyn Fn(f64) -> f32 + Sync),
    wet: f32,
    sends: [Vec<f32>; 2],
    pub heard: Envelope,
}

impl<'a> Voice<'a> {
    /// `space` says how loud the room is at a beat, in decibels.
    pub fn new(lane: &'a Lane, beat: f64, space: &'a (dyn Fn(f64) -> f32 + Sync)) -> Self {
        let room = EffectConfig {
            kind: "reverb".into(),
            enabled: true,
            params: [
                ("size", 38.0),
                ("decay", 1.1),
                ("damping", 6000.0),
                ("predelay", 24.0),
                ("mix", 100.0),
            ]
            .map(|(id, value)| (id.into(), value))
            .into_iter()
            .collect(),
        };
        Self {
            moves: Moves::new(lane),
            clock: Clock {
                at: 0,
                step: 1.0 / (beat * f64::from(RATE)),
            },
            body: Both::new(Shape::Peak, 300.0, 1.0, -2.0),
            presence: Both::new(Shape::Peak, 3500.0, 0.8, 1.5),
            hiss: Both::new(Shape::HighPass, 5500.0, 0.707, 0.0),
            tame: Both::new(Shape::Peak, 7200.0, 0.9, 0.0),
            loud: 0.0,
            sharp: 0.0,
            held: 0.0,
            room: Chain::stereo(RATE, &[room]),
            room_cut: Both::new(Shape::HighPass, 300.0, 0.707, 0.0),
            space,
            wet: 0.0,
            sends: Default::default(),
            heard: Envelope::default(),
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        /// Where the compressor begins, and how much of what is above it stays.
        const EDGE: f32 = LEVEL + 1.0;
        const STAYS: f32 = 1.0 / 3.0;
        const MAKE_UP: f32 = 1.2;
        for piece in audio.chunks_mut(PIECE) {
            let (beat, next) = self.clock.beats(piece.len());
            self.moves.process(piece, beat, next);

            // Esses are only taken back where they stick out.
            let over = db(self.sharp) - db(self.loud) + 9.0;
            self.tame
                .set(Shape::Peak, 7200.0, 0.9, -over.clamp(0.0, 6.0));
            let (fast, come, go) = (pace(0.001, 1), pace(0.01, 1), pace(0.12, 1));
            for frame in piece.iter_mut() {
                let sound = self.presence.next(self.body.next(*frame));
                let hiss = self.hiss.next(sound);
                let power = sound[0] * sound[0] + sound[1] * sound[1];
                let sharp = hiss[0] * hiss[0] + hiss[1] * hiss[1];
                self.loud += (power - self.loud) * if power > self.loud { come } else { go };
                self.sharp += (sharp - self.sharp) * if sharp > self.sharp { fast } else { go };
                *frame = self.tame.next(sound);
            }
            let wanted = (1.0 - STAYS) * (db(self.loud) - EDGE).max(0.0);
            let from = ratio(MAKE_UP - self.held);
            self.held += (wanted - self.held) * 0.4;
            let to = ratio(MAKE_UP - self.held);
            let count = piece.len() as f32;
            for (n, frame) in piece.iter_mut().enumerate() {
                let gain = from + (to - from) * n as f32 / count;
                *frame = frame.map(|x| x * gain);
                self.heard.push(frame[0] * frame[0] + frame[1] * frame[1]);
            }

            for side in &mut self.sends {
                side.clear();
            }
            for frame in piece.iter() {
                let send = self.room_cut.next(*frame);
                self.sends[0].push(send[0]);
                self.sends[1].push(send[1]);
            }
            let wet = ratio((self.space)(beat));
            let step = (wet - self.wet) / count;
            for (chain, side) in self.room.iter_mut().zip(&mut self.sends) {
                chain.process(side);
            }
            for (n, frame) in piece.iter_mut().enumerate() {
                self.wet += step;
                frame[0] += self.sends[0][n] * self.wet;
                frame[1] += self.sends[1][n] * self.wet;
            }
        }
    }
}

/// A lane of drums, bass or chords, which makes room for the voice and for the kick.
pub struct Music<'a> {
    moves: Moves<'a>,
    clock: Clock,
    duck: f32,
    wide: bool,
    dips: [Both; 2],
    /// How much of a voice there is in every [`STEP`].
    voice: &'a [f32],
    /// How hard a kick from another song hits in every [`STEP`].
    kick: &'a [f32],
    /// Keeps the lowest notes in the middle.
    centre: Option<Filter>,
    low: Filter,
    /// Power below 120 Hz, which is where a kick is.
    pub thump: Envelope,
}

impl<'a> Music<'a> {
    pub fn new(lane: &'a Lane, beat: f64, voice: &'a [f32], kick: &'a [f32], bass: bool) -> Self {
        Self {
            moves: Moves::new(lane),
            clock: Clock {
                at: 0,
                step: 1.0 / (beat * f64::from(RATE)),
            },
            duck: lane.duck,
            wide: lane.duck > 0.5,
            dips: [1, 2].map(|_| Both::new(Shape::Peak, 1000.0, 1.0, 0.0)),
            voice,
            kick: if bass { kick } else { &[] },
            centre: bass.then(|| Filter::new(Shape::HighPass, RATE, 120.0, 0.707, 0.0)),
            low: Filter::new(Shape::LowPass, RATE, 120.0, 0.707, 0.0),
            thump: Envelope::default(),
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        for piece in audio.chunks_mut(PIECE) {
            let at = self.clock.at / STEP;
            let (beat, next) = self.clock.beats(piece.len());
            self.moves.process(piece, beat, next);
            let voice = self.voice.get(at).copied().unwrap_or(0.0) * self.duck;
            if self.duck > 0.0 {
                let body = if self.wide { -4.0 * voice } else { 0.0 };
                self.dips[0].set(Shape::Peak, 1100.0, 0.5, body);
                self.dips[1].set(Shape::Peak, 2900.0, 0.8, -3.0 * voice);
                for frame in piece.iter_mut() {
                    let once = self.dips[0].next(*frame);
                    *frame = self.dips[1].next(once);
                }
            }
            let kick = self.kick.get(at).copied().unwrap_or(0.0);
            let gain = ratio(-4.5 * kick);
            if let Some(centre) = &mut self.centre {
                for frame in piece.iter_mut() {
                    let middle = (frame[0] + frame[1]) * 0.5 * gain;
                    let side = centre.next((frame[0] - frame[1]) * 0.5) * gain;
                    *frame = [middle + side, middle - side];
                }
            }
            for frame in piece.iter() {
                let low = self.low.next((frame[0] + frame[1]) * 0.5);
                self.thump.push(low * low);
            }
        }
    }
}
