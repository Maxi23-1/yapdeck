//! What a mixing engineer does to each lane: makes the voice clear and even, and gives it room.

use crate::{
    plan::{Lane, Look, Spot, Stem, LEVEL},
    pulse::Pulse,
    study::db,
    tape::Reader,
    Frame, RATE,
};
use std::f32::consts::TAU;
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
struct Clock<'a> {
    at: usize,
    pulse: &'a Pulse,
}

impl Clock<'_> {
    fn beats(&mut self, frames: usize) -> (f64, f64) {
        let beat = |at: usize| self.pulse.beat(at as f64 / f64::from(RATE));
        let from = beat(self.at);
        self.at += frames;
        (from, beat(self.at))
    }
}

/// Frames in a step of [`Levels`].
pub const LEVEL_STEP: usize = 2400;

/// How loud a finished lane is over time, to the ear and where words are understood.
pub struct Levels {
    ears: [Both; 2],
    words: [Filter; 2],
    sum: [f32; 2],
    count: usize,
    /// Mean power of all, and between 1 and 4 kHz.
    pub steps: Vec<[f32; 2]>,
}

impl Levels {
    pub fn new() -> Self {
        Self {
            ears: [
                Both::new(
                    Shape::HighShelf,
                    1500.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    4.0,
                ),
                Both::new(Shape::HighPass, 38.0, 0.5, 0.0),
            ],
            words: [(Shape::HighPass, 1000.0), (Shape::LowPass, 4000.0)]
                .map(|(shape, hertz)| Filter::new(shape, RATE, hertz, 0.707, 0.0)),
            sum: [0.0; 2],
            count: 0,
            steps: Vec::new(),
        }
    }

    pub fn push(&mut self, audio: &[Frame]) {
        for frame in audio {
            let once = self.ears[0].next(*frame);
            let heard = self.ears[1].next(once);
            self.sum[0] += heard[0] * heard[0] + heard[1] * heard[1];
            let middle = (frame[0] + frame[1]) * 0.5;
            let word = self
                .words
                .iter_mut()
                .fold(middle, |x, filter| filter.next(x));
            self.sum[1] += word * word;
            self.count += 1;
            if self.count == LEVEL_STEP {
                self.steps.push(self.sum.map(|sum| sum / LEVEL_STEP as f32));
                (self.sum, self.count) = ([0.0; 2], 0);
            }
        }
    }
}

/// Two more takes of a voice, a little late and never quite in tune, one on each side.
struct Doubles {
    past: Vec<f32>,
    at: usize,
    turn: f32,
    thin: Filter,
}

impl Doubles {
    const LONG: usize = 2048;

    fn new() -> Self {
        Self {
            past: vec![0.0; Self::LONG],
            at: 0,
            turn: 0.0,
            thin: Filter::new(Shape::HighPass, RATE, 220.0, 0.707, 0.0),
        }
    }

    fn add(&mut self, piece: &mut [Frame], amount: f32) {
        for frame in piece {
            self.at = (self.at + 1) % Self::LONG;
            self.past[self.at] = self.thin.next((frame[0] + frame[1]) * 0.5);
            if amount < 0.01 {
                continue;
            }
            self.turn = (self.turn + 0.6 / RATE).fract();
            for (side, x) in frame.iter_mut().enumerate() {
                let sway = (TAU * (self.turn + 0.5 * side as f32)).sin();
                let late = (0.016 + 0.007 * side as f32 + 0.0011 * sway) * RATE;
                let (whole, t) = (late as usize, late.fract());
                let past = |by: usize| self.past[(self.at + Self::LONG - by) % Self::LONG];
                *x += (past(whole) * (1.0 - t) + past(whole + 1) * t) * amount;
            }
        }
    }
}

/// Something that is done to a lane for a while, and that comes and goes without a click.
struct Colour {
    spot: Spot,
    /// What the chain does, one for each ear. A telephone is only made of filters.
    chain: Option<[Chain; 2]>,
    band: [Both; 3],
    sides: [Vec<f32>; 2],
    /// How much of it there is now.
    amount: f32,
    /// Frames since it went.
    gone: usize,
}

impl Colour {
    /// Frames that a hall rings after the last sound in it.
    const RINGS: usize = 5 * RATE as usize;

    fn new(spot: Spot) -> Self {
        let chain = |kind: &str, params: &[(&str, f32)]| {
            let config = EffectConfig {
                kind: kind.into(),
                enabled: true,
                params: params
                    .iter()
                    .map(|(id, value)| ((*id).into(), *value))
                    .collect(),
            };
            Some(Chain::stereo(RATE, &[config]))
        };
        let chain = match spot.look {
            Look::Phone => None,
            Look::Hall => chain(
                "reverb",
                &[
                    ("size", 80.0),
                    ("decay", 3.6),
                    ("damping", 5000.0),
                    ("predelay", 30.0),
                    ("mix", 100.0),
                ],
            ),
            Look::Jet => chain(
                "flanger",
                &[
                    ("rate", 0.11),
                    ("depth", 5.0),
                    ("feedback", 62.0),
                    ("mix", 50.0),
                ],
            ),
            Look::Waves => chain(
                "phaser",
                &[
                    ("rate", 0.22),
                    ("depth", 85.0),
                    ("feedback", 45.0),
                    ("mix", 50.0),
                ],
            ),
            Look::Crush => chain("crusher", &[("bits", 8.0), ("rate", 7000.0), ("mix", 75.0)]),
        };
        Self {
            spot,
            chain,
            band: [
                Both::new(Shape::HighPass, 330.0, 0.8, 0.0),
                Both::new(Shape::LowPass, 3600.0, 0.8, 0.0),
                Both::new(Shape::Peak, 1500.0, 0.9, 5.0),
            ],
            sides: Default::default(),
            amount: 0.0,
            gone: Self::RINGS,
        }
    }

    fn process(&mut self, piece: &mut [Frame], beat: f64) {
        let is_on = (self.spot.from..self.spot.to).contains(&beat);
        self.gone = if is_on {
            0
        } else {
            self.gone.saturating_add(piece.len())
        };
        let is_hall = self.spot.look == Look::Hall;
        let rests = if is_hall {
            Self::RINGS
        } else {
            RATE as usize / 4
        };
        if self.gone > rests {
            self.amount = 0.0;
            return;
        }
        let from = self.amount;
        let wanted = if is_on { 1.0 } else { 0.0 };
        self.amount += (wanted - self.amount) * pace(0.012, piece.len());
        let step = (self.amount - from) / piece.len() as f32;
        let share = |n: usize| from + step * n as f32;
        let Some(chain) = &mut self.chain else {
            for (n, frame) in piece.iter_mut().enumerate() {
                let thin = self.band.iter_mut().fold(*frame, |x, both| both.next(x));
                // Such a small speaker is always close to its limit.
                let small = thin.map(|x| (x * 3.0).tanh() * 0.55);
                // Enough of the voice stays to know that it is the same one.
                let share = 0.85 * share(n);
                *frame = [0, 1].map(|side| frame[side] + (small[side] - frame[side]) * share);
            }
            return;
        };
        for (side, buffer) in self.sides.iter_mut().enumerate() {
            buffer.clear();
            // What goes into the hall stops with the spot, but the hall rings on.
            let sent = |n: usize| if is_hall { share(n) } else { 1.0 };
            buffer.extend(piece.iter().enumerate().map(|(n, x)| x[side] * sent(n)));
        }
        for (chain, buffer) in chain.iter_mut().zip(&mut self.sides) {
            chain.process(buffer);
        }
        for (n, frame) in piece.iter_mut().enumerate() {
            let share = share(n);
            for (side, x) in frame.iter_mut().enumerate() {
                let made = self.sides[side][n];
                *x = if is_hall {
                    *x * (1.0 - 0.3 * share) + made * 0.55
                } else {
                    *x + (made - *x) * share
                };
            }
        }
    }
}

fn colours(lane: &Lane) -> Vec<Colour> {
    lane.spots.iter().copied().map(Colour::new).collect()
}

/// The lane that carries the melody.
pub struct Voice<'a> {
    moves: Moves<'a>,
    clock: Clock<'a>,
    /// Decibels that the room is louder by, for those who answer from further away.
    far: f32,
    wide: Reader<'a>,
    doubles: Doubles,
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
    /// Frames since there was anything to hear.
    quiet: usize,
    colours: Vec<Colour>,
    pub heard: Envelope,
}

impl<'a> Voice<'a> {
    /// `space` says how loud the room is at a beat, in decibels.
    pub fn new(lane: &'a Lane, pulse: &'a Pulse, space: &'a (dyn Fn(f64) -> f32 + Sync)) -> Self {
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
            clock: Clock { at: 0, pulse },
            far: if lane.guest { 5.0 } else { 0.0 },
            wide: Reader::new(&lane.wide),
            doubles: Doubles::new(),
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
            quiet: 0,
            colours: colours(lane),
            heard: Envelope::default(),
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        /// Where the compressor begins, and how much of what is above it stays.
        const EDGE: f32 = LEVEL - 6.0;
        const STAYS: f32 = 0.45;
        const MAKE_UP: f32 = 3.8;
        /// Frames after which the room has fallen silent too.
        const RINGS: usize = 5 * RATE as usize;
        for piece in audio.chunks_mut(PIECE) {
            let (beat, next) = self.clock.beats(piece.len());
            self.moves.process(piece, beat, next);
            let is_quiet = piece.iter().flatten().all(|x| x.abs() < 3e-5);
            self.quiet = if is_quiet {
                self.quiet + piece.len()
            } else {
                0
            };
            if self.quiet > RINGS {
                piece.fill([0.0; 2]);
                piece.iter().for_each(|_| self.heard.push(0.0));
                continue;
            }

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
            for colour in &mut self.colours {
                colour.process(piece, beat);
            }
            self.doubles.add(piece, 0.42 * self.wide.value(beat));

            for side in &mut self.sends {
                side.clear();
            }
            for frame in piece.iter() {
                let send = self.room_cut.next(*frame);
                self.sends[0].push(send[0]);
                self.sends[1].push(send[1]);
            }
            let wet = ratio((self.space)(beat) + self.far);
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
    clock: Clock<'a>,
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
    colours: Vec<Colour>,
}

impl<'a> Music<'a> {
    pub fn new(lane: &'a Lane, pulse: &'a Pulse, voice: &'a [f32], kick: &'a [f32]) -> Self {
        let bass = lane.stem == Stem::Bass;
        Self {
            moves: Moves::new(lane),
            clock: Clock { at: 0, pulse },
            duck: lane.duck,
            wide: lane.duck > 0.9,
            dips: [1, 2].map(|_| Both::new(Shape::Peak, 1000.0, 1.0, 0.0)),
            voice,
            kick: if bass { kick } else { &[] },
            centre: bass.then(|| Filter::new(Shape::HighPass, RATE, 120.0, 0.707, 0.0)),
            low: Filter::new(Shape::LowPass, RATE, 120.0, 0.707, 0.0),
            thump: Envelope::default(),
            colours: colours(lane),
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        for piece in audio.chunks_mut(PIECE) {
            let at = self.clock.at / STEP;
            let (beat, next) = self.clock.beats(piece.len());
            self.moves.process(piece, beat, next);
            let voice = self.voice.get(at).copied().unwrap_or(0.0) * self.duck;
            if self.duck > 0.0 {
                let body = if self.wide { -2.5 * voice } else { 0.0 };
                self.dips[0].set(Shape::Peak, 1100.0, 0.5, body);
                self.dips[1].set(Shape::Peak, 2900.0, 0.8, -4.0 * voice);
                for frame in piece.iter_mut() {
                    let once = self.dips[0].next(*frame);
                    *frame = self.dips[1].next(once);
                }
            }
            for colour in &mut self.colours {
                colour.process(piece, beat);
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
