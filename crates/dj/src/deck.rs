//! One turntable: where it is in the song, what moves it, and its channel on the mixer.

use crate::{
    fx::Rack,
    grid::{fold, wrap, Grid, BAR},
    reader::Reader,
    stretch::Stretch,
    tape::{Loop, Tape, PARTS},
    tone::{Bands, Sweep},
    Frame, Track, BLOCK, RATE,
};
use std::sync::Arc;

const FRAMES: f64 = RATE as f64;
/// Blends what played before a jump into what plays after it.
const BLEND: usize = 384;
pub const CUES: usize = 8;
/// Shortest and longest loop, in beats.
const LOOPS: (f64, f64) = (1.0 / 32.0, 64.0);
/// Fastest a hand or a spin can move a record.
const FASTEST: f64 = 24.0;

/// Moves the record instead of the motor.
#[derive(Clone, Copy, Debug)]
enum Grip {
    /// The hand of the user, which wants the record at this frame.
    Hand { wanted: f64 },
    /// Let go: it slides back to what the motor does.
    Sliding,
    /// Slows down until it stops.
    Brake { seconds: f64 },
    /// Thrown backwards.
    Spin { left: f64 },
}

/// What the other deck is doing, for one that follows it.
#[derive(Clone, Copy, Debug)]
pub struct Lead {
    /// Beat that is heard, and beats a second.
    pub beat: f64,
    pub pace: f64,
}

/// A value that glides to where it is set, once for each block.
#[derive(Clone, Copy, Debug)]
pub struct Knob {
    pub set: f32,
    now: f32,
}

impl Knob {
    pub fn new(value: f32) -> Self {
        Self {
            set: value,
            now: value,
        }
    }

    /// Where it was and where it gets to in this block.
    pub fn glide(&mut self) -> (f32, f32) {
        let from = self.now;
        let step = (self.set - from) * 0.32;
        self.now = if (self.set - from).abs() < 1e-3 {
            self.set
        } else {
            from + step
        };
        (from, self.now)
    }

    fn jump(&mut self, value: f32) {
        (self.set, self.now) = (value, value);
    }
}

pub struct Deck {
    reader: Option<Reader>,
    leaving: Option<(Reader, usize, f64)>,
    /// They change hands on the audio thread, where moving an address is all it should cost.
    #[allow(clippy::vec_box)]
    spare: Vec<Box<Stretch>>,

    pub playing: bool,
    /// Plays only for as long as the cue button is held.
    held: bool,
    /// What the tempo slider says. 1 is the song's own speed.
    pub tempo: f64,
    /// Follows the other deck.
    pub sync: bool,
    /// The pitch stays when the tempo changes.
    pub lock: bool,
    pub semitones: f32,
    /// A push while a button is held.
    pub bend: f64,
    speed: f64,
    grip: Option<Grip>,
    /// Where the song would be without the loop or the hand.
    ghost: Option<f64>,
    pub cue: f64,
    pub cues: [Option<f64>; CUES],
    pub looped: Option<Loop>,
    /// Length of the loop in beats, on or off.
    pub loop_beats: f64,
    rolling: bool,
    /// The whole song is over.
    pub ended: bool,

    pub gain: Knob,
    pub bands: [Knob; 3],
    pub sweep: Knob,
    pub volume: Knob,
    pub parts: [Knob; PARTS],
    pub preview: bool,
    filter: (Bands, Sweep),
    pub rack: Rack,
    pulse: f64,
    /// It was moving during the last block.
    sounding: bool,
    pub peak: f32,
    /// This block after the tone controls, before the fader.
    pub block: Vec<Frame>,
    old: Vec<Frame>,
}

impl Deck {
    pub fn new() -> Self {
        Self {
            reader: None,
            leaving: None,
            spare: Vec::new(),
            playing: false,
            held: false,
            tempo: 1.0,
            sync: true,
            lock: true,
            semitones: 0.0,
            bend: 0.0,
            speed: 1.0,
            grip: None,
            ghost: None,
            cue: 0.0,
            cues: [None; CUES],
            looped: None,
            loop_beats: 4.0,
            rolling: false,
            ended: false,
            gain: Knob::new(1.0),
            bands: [Knob::new(1.0); 3],
            sweep: Knob::new(0.0),
            volume: Knob::new(1.0),
            parts: [Knob::new(1.0); PARTS],
            preview: false,
            filter: (Bands::new(), Sweep::new()),
            rack: Rack::new(),
            pulse: 2.0,
            sounding: false,
            peak: 0.0,
            block: vec![[0.0; 2]; BLOCK],
            old: vec![[0.0; 2]; BLOCK],
        }
    }

    pub fn track(&self) -> Option<&Arc<Track>> {
        self.reader.as_ref().map(|reader| &reader.tape.track)
    }

    fn grid(&self) -> Option<Grid> {
        self.track().map(|track| track.grid())
    }

    /// The moment that is heard, in seconds.
    pub fn at(&self) -> f64 {
        self.reader
            .as_ref()
            .map_or(0.0, |reader| reader.at / FRAMES)
    }

    pub fn ghost(&self) -> Option<f64> {
        self.ghost.map(|at| at / FRAMES)
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Whether anything comes out of it, echoes included.
    pub fn is_busy(&self) -> bool {
        self.playing || self.grip.is_some() || self.leaving.is_some() || self.rack.is_ringing()
    }

    pub fn is_touched(&self) -> bool {
        matches!(self.grip, Some(Grip::Hand { .. }))
    }

    pub fn load(&mut self, track: Arc<Track>) {
        self.stop_at_once();
        let start = track.start;
        self.gain.jump(track.gain);
        for part in &mut self.parts {
            part.jump(1.0);
        }
        self.cues = [None; CUES];
        self.cue = start;
        self.looped = None;
        self.ghost = None;
        self.rolling = false;
        self.semitones = 0.0;
        self.ended = false;
        self.reader = Some(Reader::record(
            Tape::new(track, [1.0; PARTS]),
            start * FRAMES,
        ));
    }

    pub fn unload(&mut self) {
        self.stop_at_once();
        self.reader = None;
        self.looped = None;
    }

    fn stop_at_once(&mut self) {
        self.leave();
        self.playing = false;
        self.held = false;
        self.grip = None;
        self.bend = 0.0;
    }

    /// Lets what plays now fade out while something else begins.
    fn leave(&mut self) {
        let Some(reader) = self.reader.take() else {
            return;
        };
        if !reader.heard {
            // Replaced before it began. What fades out goes on doing so.
            return self.keep(reader);
        }
        if self.sounding {
            // Two in a row happen when somebody taps quickly. The older one has faded enough.
            if let Some((old, ..)) = self.leaving.replace((reader, 0, self.speed)) {
                self.keep(old);
            }
        }
    }

    fn keep(&mut self, reader: Reader) {
        if self.spare.len() < 2 {
            self.spare.extend(reader.into_stretch());
        }
    }

    // Moving

    /// Beats a second that echoes repeat in. They go on when the record is braked or stops.
    pub fn pulse(&self) -> f64 {
        self.pulse
    }

    /// Beats a second that are heard.
    pub fn pace(&self) -> f64 {
        self.grid()
            .map_or(2.0, |grid| grid.pace_at(self.at()) * self.speed)
    }

    pub fn lead(&self) -> Option<Lead> {
        let grid = self.grid()?;
        Some(Lead {
            beat: grid.beat_at(self.ghost().unwrap_or(self.at())),
            pace: grid.pace_at(self.at()) * self.target(None),
        })
    }

    /// Speed that keeps up with another deck, without the small corrections.
    pub fn matched(&self, lead: Lead) -> f64 {
        let Some(grid) = self.grid().filter(|grid| !grid.is_empty()) else {
            return self.tempo;
        };
        let own = grid.pace_at(self.at());
        lead.pace * fold(own, lead.pace) / own
    }

    /// How far this deck is behind the other one, in beats of the other one.
    fn lag(&self, lead: Lead) -> Option<f64> {
        let grid = self.grid().filter(|grid| !grid.is_empty())?;
        let at = self.at();
        let fold = fold(grid.pace_at(at), lead.pace);
        Some(wrap(lead.beat - grid.beat_at(at) / fold))
    }

    /// What the motor should be doing.
    fn target(&self, lead: Option<Lead>) -> f64 {
        let follows = lead.filter(|_| self.sync);
        let Some(lead) = follows else {
            return self.tempo * (1.0 + self.bend);
        };
        let speed = self.matched(lead);
        if self.bend != 0.0 {
            return speed * (1.0 + self.bend);
        }
        // Less than a thousandth of a beat is as good as together.
        let push = match self.lag(lead) {
            Some(lag) if lag.abs() > 0.001 => (lag * 0.6).clamp(-0.04, 0.04),
            _ => 0.0,
        };
        speed * (1.0 + push)
    }

    /// Goes to a moment at once. What played before fades out meanwhile.
    pub fn jump(&mut self, seconds: f64) {
        let Some(reader) = &self.reader else { return };
        let end = reader.tape.track.pcm.frames() as f64;
        let at = (seconds * FRAMES).clamp(-FRAMES * 4.0, end).round();
        let tape = reader.tape.clone();
        if self
            .looped
            .is_some_and(|l| at < l.from as f64 || at >= l.to as f64)
        {
            self.looped = None;
            self.rolling = false;
        }
        self.ghost = None;
        self.ended = false;
        self.leave();
        self.reader = Some(Reader::record(tape, at));
    }

    /// Goes to a moment, but stays where it is inside of the beat, so the rhythm goes on.
    pub fn jump_in_time(&mut self, seconds: f64, quantized: bool) {
        let grid = self
            .grid()
            .filter(|grid| quantized && self.playing && !grid.is_empty());
        let Some(grid) = grid else {
            return self.jump(seconds);
        };
        let inside = wrap(grid.beat_at(self.at()));
        self.jump(grid.time_of(grid.beat_at(seconds) + inside));
    }

    /// Jumps by a number of beats. An active loop comes along.
    pub fn skip(&mut self, beats: f64) {
        let Some(grid) = self.grid() else { return };
        let to = grid.time_of(grid.beat_at(self.at()) + beats);
        let looped = self.looped.map(|looped| {
            let shift = |frame: i64| {
                let beat = grid.beat_at(frame as f64 / FRAMES) + beats;
                (grid.time_of(beat) * FRAMES).round() as i64
            };
            Loop {
                from: shift(looped.from),
                to: shift(looped.to),
            }
        });
        self.looped = looped;
        self.jump(to);
    }

    /// Starts so that the beats, and the bars, fall on those of the other deck.
    pub fn play(&mut self, lead: Option<Lead>) {
        if self.reader.is_none() || self.playing {
            self.held = false;
            return;
        }
        if self.ended {
            self.jump(self.cue);
        }
        self.held = false;
        self.grip = None;
        self.playing = true;
        self.speed = self.target(lead);
        if let (Some(lead), true) = (lead, self.sync) {
            self.align(lead);
        }
    }

    /// Moves by at most half a bar, so that both decks count the same.
    pub fn align(&mut self, lead: Lead) {
        let Some(grid) = self.grid().filter(|grid| !grid.is_empty()) else {
            return;
        };
        let own = grid.beat_at(self.at());
        let fold = fold(grid.pace_at(self.at()), lead.pace);
        let bar = BAR * fold.max(1.0);
        let off = lead.beat * fold - own;
        let off = off - (off / bar).round() * bar;
        self.jump(grid.time_of(own + off));
    }

    pub fn pause(&mut self) {
        // What still sounds fades out on its own, and the song stays exactly here.
        self.renew();
        self.playing = false;
        self.held = false;
        self.grip = None;
        self.ghost = None;
        if self.rolling {
            self.looped = None;
            self.rolling = false;
        }
    }

    /// The cue button of a club player. Elsewhere it marks the place, on the mark it plays while it
    /// is held, and while the song plays it goes back there and waits.
    pub fn press_cue(&mut self, quantized: bool) {
        if self.playing && !self.held {
            self.pause();
            return self.jump(self.cue);
        }
        if (self.at() - self.cue).abs() < 0.02 {
            self.playing = true;
            self.held = true;
            self.speed = self.tempo;
            return;
        }
        let at = self.at();
        self.cue = match self.grid() {
            Some(grid) if quantized && !grid.is_empty() => grid.snap(at, 1.0),
            _ => at,
        };
        self.jump(self.cue);
    }

    pub fn release_cue(&mut self) {
        if self.held {
            self.pause();
            self.jump(self.cue);
        }
    }

    pub fn press_hot(&mut self, index: usize, quantized: bool, lead: Option<Lead>) {
        let Some(slot) = self.cues.get(index).copied() else {
            return;
        };
        match slot {
            Some(at) => {
                self.jump_in_time(at, quantized);
                if !self.playing {
                    self.cue = at;
                    self.play(lead);
                }
            }
            None => {
                let at = self.at();
                self.cues[index] = Some(match self.grid() {
                    Some(grid) if quantized && !grid.is_empty() => grid.snap(at, 1.0),
                    _ => at,
                });
            }
        }
    }

    // Loops

    fn set_loop(&mut self, looped: Option<Loop>) {
        let old = std::mem::replace(&mut self.looped, looped);
        let Some(reader) = &self.reader else { return };
        if let Some(looped) = looped {
            if reader.at >= looped.to as f64 {
                let to = looped.wrap(reader.at) / FRAMES;
                let ghost = self.ghost;
                self.jump(to);
                self.ghost = ghost;
                return;
            }
        }
        if reader.disagrees(old, looped) {
            self.renew();
        }
    }

    /// Reads the same place once more, because what was read ahead is not what should come.
    fn renew(&mut self) {
        let Some(reader) = &self.reader else { return };
        let (tape, at) = (reader.tape.clone(), reader.at);
        self.leave();
        self.reader = Some(Reader::record(tape, at));
    }

    /// Repeats the beats around here.
    pub fn start_loop(&mut self, beats: f64, quantized: bool) {
        let Some(grid) = self.grid() else { return };
        self.loop_beats = beats.clamp(LOOPS.0, LOOPS.1);
        let mut from = grid.beat_at(self.at());
        if quantized && !grid.is_empty() {
            // The beat that has just begun, or the one that is about to.
            let step = self.loop_beats.min(1.0);
            from = (from / step + 0.12).floor() * step;
        }
        self.place_loop(&grid, from);
    }

    fn place_loop(&mut self, grid: &Grid, from: f64) {
        let frame = |beat: f64| (grid.time_of(beat) * FRAMES).round() as i64;
        self.set_loop(Some(Loop {
            from: frame(from),
            to: frame(from + self.loop_beats).max(frame(from) + 64),
        }));
    }

    pub fn end_loop(&mut self) {
        self.set_loop(None);
        if std::mem::take(&mut self.rolling) {
            self.return_to_ghost();
        }
    }

    /// Another length, from the same start.
    pub fn resize_loop(&mut self, beats: f64) {
        self.loop_beats = beats.clamp(LOOPS.0, LOOPS.1);
        if let (Some(looped), Some(grid)) = (self.looped, self.grid()) {
            self.place_loop(&grid, grid.beat_at(looped.from as f64 / FRAMES));
        }
    }

    /// Repeats while the song goes on underneath.
    pub fn roll(&mut self, beats: f64) {
        let at = self.reader.as_ref().map(|reader| reader.at);
        self.ghost = self.ghost.or(at);
        let kept = self.loop_beats;
        if self.rolling && self.looped.is_some() {
            self.resize_loop(beats);
        } else {
            self.start_loop(beats, true);
        }
        self.loop_beats = kept;
        self.rolling = true;
    }

    fn return_to_ghost(&mut self) {
        if let Some(ghost) = self.ghost.take() {
            if self.playing {
                self.jump(ghost / FRAMES);
            }
        }
    }

    // Hands

    /// The hand lands on the record.
    pub fn touch(&mut self) {
        let Some(reader) = &self.reader else { return };
        if self.playing && self.ghost.is_none() {
            self.ghost = Some(reader.at);
        }
        self.ended = false;
        self.grip = Some(Grip::Hand { wanted: reader.at });
    }

    /// Moves the record by a stretch of the song, in seconds.
    pub fn drag(&mut self, seconds: f64) {
        if let Some(Grip::Hand { wanted }) = &mut self.grip {
            *wanted += seconds * FRAMES;
        }
    }

    /// The hand lets go. With `slip`, the song is where it would have been.
    pub fn let_go(&mut self, slip: bool) {
        if !self.is_touched() {
            return;
        }
        self.grip = Some(Grip::Sliding);
        if self.playing && slip {
            self.grip = None;
            self.return_to_ghost();
        } else {
            self.ghost = None;
        }
    }

    pub fn brake(&mut self, seconds: f64) {
        if self.playing {
            self.grip = Some(Grip::Brake { seconds });
        }
    }

    pub fn spin_back(&mut self) {
        if self.playing {
            self.grip = Some(Grip::Spin { left: 1.0 });
        }
    }

    /// Speed at the end of this block.
    fn steer(&mut self, lead: Option<Lead>) -> f64 {
        let motor = if self.playing { self.target(lead) } else { 0.0 };
        if self.playing {
            self.pulse = self
                .grid()
                .map_or(2.0, |grid| grid.pace_at(self.at()) * motor)
                .max(0.5);
        }
        let seconds = BLOCK as f64 / FRAMES;
        let Some(grip) = &mut self.grip else {
            return motor;
        };
        let at = self.reader.as_ref().map_or(0.0, |reader| reader.at);
        match grip {
            Grip::Hand { wanted } => {
                // A spring that is damped just enough not to swing.
                const STIFF: f64 = 95.0;
                let missing = (*wanted - at) / FRAMES;
                let push = STIFF * STIFF * missing - 2.0 * STIFF * self.speed;
                (self.speed + push * seconds).clamp(-FASTEST, FASTEST)
            }
            Grip::Sliding => {
                // A record that was thrown takes longer to come back.
                let gap = motor - self.speed;
                let time = 0.035 + 0.045 * gap.abs().min(9.0);
                if gap.abs() < 0.004 {
                    self.grip = None;
                    return motor;
                }
                self.speed + gap * (1.0 - (-seconds / time).exp())
            }
            Grip::Brake { seconds: long } => {
                if self.speed <= 0.0 {
                    self.playing = false;
                    self.grip = None;
                    return 0.0;
                }
                (self.speed - seconds / *long).max(0.0)
            }
            Grip::Spin { left } => {
                *left -= seconds / 0.95;
                if *left <= 0.0 {
                    self.playing = false;
                    self.grip = None;
                    return 0.0;
                }
                let speed = -7.5 * *left * *left;
                self.speed + (speed - self.speed) * 0.35
            }
        }
    }

    // Sound

    /// Renders one block into `self.block`: the song after gain, bands and filter.
    pub fn render(&mut self, lead: Option<Lead>) {
        let first = self.speed;
        let last = self.steer(lead);
        let moving = self.playing || self.grip.is_some();
        self.speed = last;

        let mut block = std::mem::take(&mut self.block);
        block.fill([0.0; 2]);
        let parts = self.parts.each_mut().map(|part| part.glide().1);
        if moving {
            self.pick_mode(last);
            if let Some(reader) = &mut self.reader {
                reader.tape.parts = parts;
                reader.render(first, last, self.looped, &mut block);
            }
            if !self.sounding {
                // Nothing starts with a click.
                let count = block.len() as f32;
                for (n, frame) in block.iter_mut().enumerate() {
                    *frame = frame.map(|sample| sample * n as f32 / count);
                }
            }
        }
        self.sounding = moving;
        self.blend(&mut block);
        self.shape(&mut block);
        self.block = block;
        self.advance_ghost();
        self.look_for_the_end();
    }

    /// Stretches only when that is needed: a record at its own speed sounds best untouched.
    fn pick_mode(&mut self, speed: f64) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        // Nobody hears a pitch that is off by this little, and it stays as it is around the edge.
        let edge = if reader.is_stretched() { 1e-5 } else { 0.003 };
        let is_plain = (speed - 1.0).abs() < edge && self.semitones == 0.0;
        let wanted = self.lock && self.grip.is_none() && !is_plain && speed > 0.25;
        reader.set_pitch(self.semitones);
        if wanted == reader.is_stretched() {
            return;
        }
        let (tape, at) = (reader.tape.clone(), reader.at);
        let next = if wanted {
            let stretch = self.spare.pop().unwrap_or_default();
            Reader::stretched(tape, at, stretch, speed, self.semitones, self.looped)
        } else {
            Reader::record(tape, at)
        };
        self.leave();
        self.reader = Some(next);
    }

    fn blend(&mut self, block: &mut [Frame]) {
        let Some((reader, done, speed)) = &mut self.leaving else {
            return;
        };
        self.old.resize(block.len(), [0.0; 2]);
        reader.render(*speed, *speed, None, &mut self.old);
        for (new, old) in block.iter_mut().zip(&self.old) {
            let t = (*done as f32 / BLEND as f32).min(1.0);
            for (new, old) in new.iter_mut().zip(old) {
                *new = *new * t + old * (1.0 - t);
            }
            *done += 1;
        }
        if *done >= BLEND {
            if let Some((reader, ..)) = self.leaving.take() {
                self.keep(reader);
            }
        }
    }

    fn shape(&mut self, block: &mut [Frame]) {
        let (from, to) = self.gain.glide();
        for (n, frame) in block.iter_mut().enumerate() {
            let gain = from + (to - from) * n as f32 / BLOCK as f32;
            *frame = frame.map(|sample| sample * gain);
        }
        let bands = self.bands.each_mut().map(Knob::glide);
        self.filter
            .0
            .process(block, bands.map(|b| b.0), bands.map(|b| b.1));
        let (from, to) = self.sweep.glide();
        self.filter.1.process(block, from, to);
        let beat = self.grid().map_or(0.0, |grid| grid.beat_at(self.at()));
        let pace = self.pace().abs().max(0.5);
        self.rack.insert(block, beat, pace);
    }

    fn advance_ghost(&mut self) {
        if self.playing && (self.is_touched() || self.rolling) {
            let speed = self.target(None);
            self.ghost = self.ghost.map(|at| at + speed * BLOCK as f64);
        }
    }

    fn look_for_the_end(&mut self) {
        let Some(reader) = &self.reader else { return };
        let end = reader.tape.track.pcm.frames() as f64;
        if self.playing && self.grip.is_none() && reader.at >= end {
            self.playing = false;
            self.ended = true;
        }
    }
}
