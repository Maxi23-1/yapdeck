//! One turntable: where it is in the song, what moves it, and its channel on the mixer.

use crate::{
    bin::{Bin, Waste},
    fx::Rack,
    grid::{fold, wrap, Grid, BAR},
    grip::{Grip, Hand, Move, FASTEST},
    knob::{Knob, Layer},
    look::Look,
    reader::{Buffers, Reader},
    stretch::Stretch,
    study::DRUMS,
    tape::{Loop, PARTS},
    tone::{Bands, Sweep},
    Frame, Track, BLOCK, RATE,
};
use std::sync::Arc;

const FRAMES: f64 = RATE as f64;
/// Blends what played before a jump into what plays after it.
const BLEND: usize = 384;
/// Frames of the song that a new look gets before anybody hears it.
const WARM: usize = 1152;
pub const CUES: usize = 8;
/// Shortest and longest loop, in beats.
const LOOPS: (f64, f64) = (1.0 / 32.0, 64.0);
/// Nobody hears less than this.
const FLOOR: f32 = 1e-5;
/// A deck that stands still sleeps after this many silent frames, or after so many of any kind, as
/// some effects never fall silent.
const QUIET: usize = RATE as usize / 20;
const LONGEST_TAIL: usize = RATE as usize * 8;

/// What the leading deck is doing, for one that follows it.
#[derive(Clone, Copy, Debug)]
pub struct Lead {
    /// Beat that is heard, and beats a second.
    pub beat: f64,
    pub pace: f64,
}

/// What still sounds while something else begins.
struct Leaving {
    reader: Reader,
    speed: f64,
    /// Frames of the blend that are over.
    done: usize,
}

/// A look on its way out, with the song as it needs it, or with nothing but what still rings.
struct Undressing {
    look: Option<Box<Look>>,
    song: Option<(Reader, f64)>,
    done: usize,
}

/// What the tempo, the lock and the pitch were before a look came, and what it made of them.
#[derive(Clone, Copy)]
struct Worn {
    before: (f64, bool, f32),
    after: (f64, bool, f32),
}

pub struct Deck {
    reader: Option<Reader>,
    leaving: Option<Leaving>,
    /// Memory for the next readers, and stretchers, which take a moment to make. They change hands
    /// on the audio thread, where moving an address is all it should cost.
    buffers: Vec<Buffers>,
    #[allow(clippy::vec_box)]
    spare: Vec<Box<Stretch>>,
    grid: Option<Grid>,

    pub playing: bool,
    /// Plays only for as long as the cue button is held.
    held: bool,
    /// What the tempo slider says. 1 is the song's own speed.
    pub tempo: f64,
    /// Follows the leading deck.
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
    /// For ways between songs and mashups, and for drops.
    pub mix: Layer,
    pub surge: Layer,
    /// The mix layer goes back to rest as soon as nothing sounds any more.
    rests_later: bool,
    /// What of it is heard directly. Echo and reverb hear all of it.
    pub dry: Knob,
    pub preview: bool,
    filter: (Bands, Sweep),
    /// How far the bands were open in the last block, while a song without parts pumps.
    open: [f32; 3],
    pub rack: Rack,
    look: Option<Box<Look>>,
    undressing: Option<Undressing>,
    /// Frames of the song that a new look has got so far.
    soaked: usize,
    next_look: Option<Option<Box<Look>>>,
    worn: Option<Worn>,
    /// Level of a deck that fades out before it stops, and how much that drops in a block.
    fading: Option<(f32, f32)>,
    pulse: f64,
    /// It was moving during the last block.
    sounding: bool,
    /// Frames since it stood still, and how many of the last ones were silent.
    still: usize,
    hushed: usize,
    pub peak: f32,
    /// This block after the tone controls, before the fader.
    pub block: Vec<Frame>,
    /// What the layers and the fade make of it, at its start and at its end.
    pub level: (f32, f32),
    old: Vec<Frame>,
    pub bin: Bin,
}

impl Deck {
    pub fn new() -> Self {
        Self {
            reader: None,
            leaving: None,
            buffers: (0..4).map(|_| Buffers::default()).collect(),
            spare: (0..2).map(|_| Box::default()).collect(),
            grid: None,
            playing: false,
            held: false,
            tempo: 1.0,
            sync: true,
            lock: true,
            semitones: 0.0,
            bend: 0.0,
            speed: 0.0,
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
            mix: Layer::new(),
            surge: Layer::new(),
            rests_later: false,
            dry: Knob::new(1.0),
            preview: false,
            filter: (Bands::new(), Sweep::new()),
            open: [1.0; 3],
            rack: Rack::new(),
            look: None,
            undressing: None,
            soaked: BLEND,
            next_look: None,
            worn: None,
            fading: None,
            pulse: 2.0,
            sounding: false,
            still: LONGEST_TAIL,
            hushed: QUIET,
            peak: 0.0,
            block: vec![[0.0; 2]; BLOCK],
            level: (1.0, 1.0),
            old: vec![[0.0; 2]; BLOCK],
            bin: Bin::new(),
        }
    }

    pub fn track(&self) -> Option<&Arc<Track>> {
        self.reader.as_ref().map(|reader| &reader.tape.track)
    }

    pub fn grid(&self) -> Option<&Grid> {
        self.grid.as_ref()
    }

    /// The beats, if there are any that something can be placed on.
    fn beats(&self) -> Option<&Grid> {
        self.grid.as_ref().filter(|grid| !grid.is_empty())
    }

    pub fn set_grid(&mut self, grid: Grid) {
        self.grid = Some(grid);
    }

    /// Frame that is heard. Effects that answer late are fed ahead of it.
    fn heard(&self) -> f64 {
        let Some(reader) = &self.reader else {
            return 0.0;
        };
        let at = reader.at - self.ahead();
        match self.looped {
            Some(looped) if at < looped.from as f64 && reader.at >= looped.from as f64 => {
                at + looped.length() as f64
            }
            _ => at,
        }
    }

    /// Frames of the song between what is read and what is heard.
    fn ahead(&self) -> f64 {
        let lag = self.look.as_ref().map_or(0, |look| look.lag);
        if self.sounding {
            lag as f64 * self.speed
        } else {
            0.0
        }
    }

    /// The moment that is heard, in seconds.
    pub fn at(&self) -> f64 {
        self.heard() / FRAMES
    }

    pub fn ghost(&self) -> Option<f64> {
        self.ghost.map(|at| at / FRAMES)
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Whether anything comes out of it, echoes included.
    pub fn is_busy(&self) -> bool {
        self.playing || self.grip.is_some() || !self.is_asleep() || self.rack.is_ringing()
    }

    fn is_asleep(&self) -> bool {
        let moving = self.playing || self.grip.is_some() || self.sounding;
        let blending = self.leaving.is_some() || self.undressing.is_some();
        let over = self.hushed >= QUIET || self.still >= LONGEST_TAIL;
        !moving && !blending && over
    }

    pub fn is_touched(&self) -> bool {
        matches!(self.grip, Some(Grip::Hand(_)))
    }

    pub fn load(&mut self, track: Arc<Track>) {
        self.unload();
        let start = track.start;
        self.gain.jump(track.gain);
        for part in &mut self.parts {
            part.jump(1.0);
        }
        self.surge.ease();
        self.cues = [None; CUES];
        self.cue = start;
        self.semitones = 0.0;
        self.ended = false;
        self.grid = Some(track.grid());
        self.reader = Some(Reader::record(
            track,
            [1.0; PARTS],
            start * FRAMES,
            self.buffers.pop().unwrap_or_default(),
        ));
    }

    /// Empties the deck. What plays fades out in a moment.
    pub fn unload(&mut self) {
        if self.sounding && self.look.is_some() && self.undressing.is_none() {
            self.undressing = Some(Undressing {
                look: self.look.take(),
                song: self.reader.take().map(|reader| (reader, self.speed)),
                done: 0,
            });
        }
        self.wear(None, false);
        self.leave();
        self.sounding = false;
        self.playing = false;
        self.held = false;
        self.grip = None;
        self.bend = 0.0;
        self.fading = None;
        self.looped = None;
        self.ghost = None;
        self.rolling = false;
        self.grid = None;
    }

    /// Lets what plays now fade out while something else begins.
    fn leave(&mut self) {
        let Some(reader) = self.reader.take() else {
            return;
        };
        if !reader.heard || !self.sounding {
            // Replaced before it began. What fades out goes on doing so.
            return self.keep(reader);
        }
        // Two in a row happen when somebody taps quickly. The older one has faded enough.
        let old = self.leaving.replace(Leaving {
            reader,
            speed: self.speed,
            done: 0,
        });
        if let Some(old) = old {
            self.keep(old.reader);
        }
    }

    /// Takes apart what is not needed any more.
    fn keep(&mut self, reader: Reader) {
        let (buffers, stretch, track) = reader.take_apart();
        if self.buffers.len() < self.buffers.capacity() {
            self.buffers.push(buffers);
        }
        if self.spare.len() < self.spare.capacity() {
            self.spare.extend(stretch);
        }
        if Arc::strong_count(&track) == 1 {
            self.bin.put(Waste::Track(track));
        }
    }

    // Looks

    /// Puts on a look, or takes it off. `follows` says that another deck sets the tempo.
    pub fn wear(&mut self, look: Option<Box<Look>>, follows: bool) {
        if let Some(Worn { before, after }) = self.worn.take() {
            // What the user changed since then stays.
            if self.tempo == after.0 {
                self.tempo = before.0;
            }
            if self.lock == after.1 {
                self.lock = before.1;
            }
            if self.semitones == after.2 {
                self.semitones = before.2;
            }
        }
        if let Some(look) = look
            .as_ref()
            .filter(|look| look.speed != 1.0 || look.semitones != 0.0)
        {
            let before = (self.tempo, self.lock, self.semitones);
            if follows {
                (self.lock, self.semitones) = (true, look.semitones);
            } else {
                self.tempo = (self.tempo * look.speed).clamp(0.25, 4.0);
                (self.lock, self.semitones) = if look.is_record() {
                    (false, 0.0)
                } else {
                    (true, look.semitones)
                };
            }
            let after = (self.tempo, self.lock, self.semitones);
            self.worn = Some(Worn { before, after });
        }
        let is_plain = |look: &Option<Box<Look>>| look.is_none();
        if is_plain(&look) && is_plain(&self.look) && self.next_look.is_none() {
            return;
        }
        if let Some(Some(old)) = self.next_look.replace(look) {
            self.bin.put(Waste::Look(old));
        }
    }

    /// The look it has, or is about to get.
    pub fn look(&self) -> Option<&Look> {
        match &self.next_look {
            Some(next) => next.as_deref(),
            None => self.look.as_deref(),
        }
    }

    /// The tempo that is home for this song.
    pub fn home(&self) -> f64 {
        match &self.worn {
            Some(worn) if worn.after.0 != worn.before.0 => worn.after.0 / worn.before.0,
            _ => 1.0,
        }
    }

    fn change_look(&mut self) {
        if self.undressing.is_some() {
            return;
        }
        let Some(next) = self.next_look.take() else {
            return;
        };
        let at = self.heard();
        let look = std::mem::replace(&mut self.look, next);
        self.soaked = 0;
        let old = self.reader.take_if(|_| self.sounding);
        if let Some(reader) = &old {
            // Both the old and the new effects get the song from where they need it.
            // The new ones have already heard a little, so that a compressor or a gate is awake.
            let early = if self.look.is_some() { WARM } else { 0 };
            let next = self.another(reader, at - early as f64 * self.speed);
            self.reader = Some(next);
            self.pick_mode(self.speed);
            self.prime(early);
        }
        self.undressing = Some(Undressing {
            look,
            song: old.map(|reader| (reader, self.speed)),
            done: 0,
        });
    }

    /// Runs the effects up to the moment that is heard next, as they answer a little late. The song
    /// is `early` frames before that moment.
    fn prime(&mut self, early: usize) {
        let (Some(look), Some(reader)) = (&mut self.look, &mut self.reader) else {
            return;
        };
        let mut left = look.lag + early;
        while left > 0 {
            let count = left.min(BLOCK);
            let warm = &mut self.old[..count];
            reader.render(self.speed, self.speed, self.looped, warm);
            for frame in warm.iter_mut() {
                *frame = frame.map(|sample| sample * self.gain.set);
            }
            soak(&mut self.soaked, warm);
            look.process(warm, self.pulse);
            left -= count;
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
        let Some(grid) = self.beats() else {
            return self.tempo;
        };
        let own = grid.pace_at(self.at());
        lead.pace * fold(own, lead.pace) / own
    }

    /// Beats of this song for each one of the leading deck.
    pub fn fold(&self, lead: Lead) -> f64 {
        self.beats()
            .map_or(1.0, |grid| fold(grid.pace_at(self.at()), lead.pace))
    }

    /// How far this deck is behind the leading one, in beats of that one.
    fn lag(&self, lead: Lead) -> Option<f64> {
        let grid = self.beats()?;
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

    /// A reader for the same song at another place.
    fn another(&mut self, reader: &Reader, at: f64) -> Reader {
        let parts = reader.tape.parts;
        let buffers = self.buffers.pop().unwrap_or_default();
        Reader::record(reader.tape.track.clone(), parts, at, buffers)
    }

    /// Goes to a moment at once. What played before fades out meanwhile.
    pub fn jump(&mut self, seconds: f64) {
        let Some(reader) = self.reader.take() else {
            return;
        };
        let end = reader.tape.track.pcm.frames() as f64;
        let mut at = (seconds * FRAMES).clamp(-FRAMES * 4.0, end).round();
        if self
            .looped
            .is_some_and(|l| at < l.from as f64 || at >= l.to as f64)
        {
            self.looped = None;
            self.rolling = false;
        }
        at += self.ahead();
        if let Some(looped) = self.looped {
            at = looped.wrap(at);
        }
        let next = self.another(&reader, at);
        self.reader = Some(reader);
        self.ghost = None;
        self.ended = false;
        self.leave();
        self.reader = Some(next);
    }

    /// Goes to a moment without a trace of what played before. For the first beat after a silence,
    /// which should not have to fade in.
    pub fn cut_to(&mut self, seconds: f64) {
        self.silence();
        self.end_loop();
        self.jump(seconds);
    }

    /// Whatever sounds is gone, without a fade.
    fn silence(&mut self) {
        self.sounding = false;
        self.hushed = 0;
        if let Some(old) = self.leaving.take() {
            self.keep(old.reader);
        }
    }

    /// Goes to a moment, but stays where it is inside of the beat, so the rhythm goes on.
    pub fn jump_in_time(&mut self, seconds: f64, quantized: bool) {
        let to = self
            .beats()
            .filter(|_| quantized && self.playing)
            .map(|grid| {
                let inside = wrap(grid.beat_at(self.at()));
                grid.time_of(grid.beat_at(seconds) + inside)
            });
        self.jump(to.unwrap_or(seconds));
    }

    /// Jumps by a number of beats. An active loop comes along.
    pub fn skip(&mut self, beats: f64) {
        let Some(grid) = &self.grid else { return };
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

    /// Starts so that the beats, and the bars, fall on those of the leading deck.
    pub fn play(&mut self, lead: Option<Lead>) {
        self.fading = None;
        if self.reader.is_none() || self.playing {
            self.held = false;
            return;
        }
        if self.ended {
            self.jump(self.cue);
        }
        if std::mem::take(&mut self.rests_later) {
            self.mix.reset();
        }
        self.held = false;
        self.grip = None;
        self.playing = true;
        self.speed = self.target(lead);
        if let (Some(lead), true) = (lead, self.sync) {
            self.align(lead);
        }
    }

    /// Starts like a tape machine, and has its tempo after this time.
    pub fn start_up(&mut self, seconds: f64) {
        self.play(None);
        self.speed = 0.0;
        self.grip = Some(Grip::Start { seconds });
    }

    /// Moves by at most half a bar, so that both decks count the same.
    pub fn align(&mut self, lead: Lead) {
        let Some(grid) = self.beats() else {
            return;
        };
        let own = grid.beat_at(self.at());
        let fold = fold(grid.pace_at(self.at()), lead.pace);
        let bar = BAR * fold.max(1.0);
        let off = lead.beat * fold - own;
        let off = off - (off / bar).round() * bar;
        let to = grid.time_of(own + off);
        self.jump(to);
    }

    /// Moves by at most half a beat, if it is far enough off to be heard.
    pub fn catch_up(&mut self, lead: Lead) {
        let (Some(lag), Some(grid)) = (self.lag(lead), self.beats()) else {
            return;
        };
        if lag.abs() > 0.03 {
            let own = grid.beat_at(self.at());
            let to = grid.time_of(own + lag * self.fold(lead));
            self.jump(to);
        }
    }

    pub fn pause(&mut self) {
        // What still sounds fades out on its own, and the song stays exactly here.
        self.renew();
        self.playing = false;
        self.held = false;
        self.grip = None;
        self.ghost = None;
        self.fading = None;
        if self.rolling {
            self.looped = None;
            self.rolling = false;
        }
    }

    /// Gets quieter until it stops.
    pub fn fade_out(&mut self, seconds: f64) {
        if self.playing && self.fading.is_none() {
            self.fading = Some((1.0, (BLOCK as f64 / FRAMES / seconds) as f32));
        }
    }

    pub fn is_fading(&self) -> bool {
        self.fading.is_some()
    }

    /// Plays on from another moment at full speed, whatever held it before.
    pub fn strike(&mut self, seconds: f64, lead: Option<Lead>) {
        self.cut_to(seconds);
        self.grip = None;
        self.held = false;
        self.fading = None;
        self.playing = self.reader.is_some();
        self.speed = self.target(lead);
    }

    /// Lets go of the mix layer once nothing of the deck is heard any more.
    pub fn rest_later(&mut self) {
        self.rests_later = true;
    }

    /// The cue button of a club player. Elsewhere it marks the place, on the mark it plays while it
    /// is held, and while the song plays it goes back there and waits.
    pub fn press_cue(&mut self, quantized: bool) {
        if self.playing && !self.held {
            self.pause();
            return self.jump(self.cue);
        }
        if (self.at() - self.cue).abs() < 0.02 {
            self.play(None);
            self.held = true;
            self.speed = self.tempo;
            return;
        }
        self.cue = self.snapped(quantized);
        self.jump(self.cue);
    }

    /// The moment that is heard, or the beat next to it.
    fn snapped(&self, quantized: bool) -> f64 {
        let at = self.at();
        let grid = self.beats().filter(|_| quantized);
        grid.map_or(at, |grid| grid.snap(at, 1.0))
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
            None => self.cues[index] = Some(self.snapped(quantized)),
        }
    }

    // Loops

    fn set_loop(&mut self, looped: Option<Loop>) {
        let old = std::mem::replace(&mut self.looped, looped);
        let Some(reader) = &self.reader else { return };
        if let Some(looped) = looped {
            if reader.at >= looped.to as f64 {
                let to = looped.wrap(self.heard()) / FRAMES;
                let ghost = self.ghost;
                self.jump(to);
                self.ghost = ghost;
                return;
            }
        }
        if reader.disagrees(old, looped) {
            let at = reader.at;
            self.read_from(at);
        }
    }

    /// Reads the same place once more, because what was read ahead is not what should come.
    fn renew(&mut self) {
        self.read_from(self.heard());
    }

    fn read_from(&mut self, at: f64) {
        let Some(reader) = self.reader.take() else {
            return;
        };
        let next = self.another(&reader, at);
        self.reader = Some(reader);
        self.leave();
        self.reader = Some(next);
    }

    /// Repeats the beats around here.
    pub fn start_loop(&mut self, beats: f64, quantized: bool) {
        self.loop_beats = beats.clamp(LOOPS.0, LOOPS.1);
        let Some(grid) = &self.grid else { return };
        let mut from = grid.beat_at(self.at());
        if quantized && !grid.is_empty() {
            // The beat that has just begun, or the one that is about to.
            let step = self.loop_beats.min(1.0);
            from = (from / step + 0.12).floor() * step;
        }
        self.place_loop(from);
    }

    fn place_loop(&mut self, from: f64) {
        let Some(grid) = &self.grid else { return };
        let frame = |beat: f64| (grid.time_of(beat) * FRAMES).round() as i64;
        let (from, to) = (frame(from), frame(from + self.loop_beats));
        self.set_loop(Some(Loop {
            from,
            to: to.max(from + 64),
        }));
    }

    pub fn end_loop(&mut self) {
        if self.looped.is_some() {
            self.set_loop(None);
        }
        if std::mem::take(&mut self.rolling) {
            self.return_to_ghost();
        }
    }

    /// Ends what [`Self::roll`] began, but not a loop of the user.
    pub fn end_roll(&mut self) {
        if self.rolling {
            self.end_loop();
        }
    }

    /// Another length, from the same start.
    pub fn resize_loop(&mut self, beats: f64) {
        self.loop_beats = beats.clamp(LOOPS.0, LOOPS.1);
        if let (Some(looped), Some(grid)) = (self.looped, &self.grid) {
            let from = grid.beat_at(looped.from as f64 / FRAMES);
            self.place_loop(from);
        }
    }

    /// Repeats while the song goes on underneath.
    pub fn roll(&mut self, beats: f64) {
        if self.reader.is_none() {
            return;
        }
        let at = self.heard();
        self.ghost = self.ghost.or(Some(at));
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
        let at = reader.at;
        if self.playing && self.ghost.is_none() {
            self.ghost = Some(self.heard());
        }
        self.ended = false;
        self.fading = None;
        self.grip = Some(Grip::Hand(Hand::new(at)));
    }

    /// Moves the record by a stretch of the song, in seconds.
    pub fn drag(&mut self, seconds: f64) {
        if let Some(Grip::Hand(hand)) = &mut self.grip {
            hand.drag(seconds * FRAMES);
        }
    }

    /// The hand lets go. The record keeps its speed for a moment, or gets the one that the hand
    /// gave it. With `slip`, the song is then where it would have been.
    pub fn let_go(&mut self, slip: bool, speed: Option<f64>) {
        if !self.is_touched() {
            return;
        }
        if let Some(speed) = speed.filter(|speed| speed.is_finite()) {
            self.speed = speed.clamp(-FASTEST, FASTEST);
        }
        let back = self.playing && slip;
        let thrown = (self.speed - self.tempo).abs() > 1.6;
        if back && !thrown {
            self.grip = None;
            return self.return_to_ghost();
        }
        if !back {
            self.ghost = None;
        }
        self.grip = Some(Grip::Sliding { back });
    }

    pub fn brake(&mut self, seconds: f64) {
        if self.playing {
            self.forget_trick();
            self.grip = Some(Grip::Brake { seconds });
        }
    }

    pub fn spin_back(&mut self, seconds: f64) {
        if self.playing {
            self.forget_trick();
            self.grip = Some(Grip::Spin { left: 1.0, seconds });
        }
    }

    /// Plays backwards until [`Self::end_trick`].
    pub fn reverse(&mut self) {
        self.begin_trick(Grip::Back);
        if let (Some(Grip::Back), Some(at)) = (self.grip, self.reader.as_ref().map(|r| r.at)) {
            // One blends into the other, as turning a record around would click.
            self.read_from(at);
            self.speed = -self.target(None);
        }
    }

    /// Moves the record to and fro on the beat until [`Self::end_trick`].
    pub fn scratch(&mut self) {
        let beat = self.beats().map_or(0.0, |grid| grid.beat_at(self.at()));
        self.begin_trick(Grip::Scratch {
            beat,
            pace: self.pulse,
        });
    }

    fn begin_trick(&mut self, trick: Grip) {
        if !self.playing || self.is_touched() {
            return;
        }
        self.ghost = self.ghost.or(Some(self.heard()));
        self.fading = None;
        self.grip = Some(trick);
    }

    /// The song is then where it would have been.
    pub fn end_trick(&mut self) {
        if self.is_tricking() {
            self.grip = None;
            self.return_to_ghost();
            self.speed = self.target(None);
        }
    }

    /// Something else moves the record from here on, and it does not come back.
    fn forget_trick(&mut self) {
        if self.is_tricking() {
            self.ghost = None;
        }
    }

    fn is_tricking(&self) -> bool {
        matches!(self.grip, Some(Grip::Back | Grip::Scratch { .. }))
    }

    /// Makes the motor weaker for as long as it is not 1, and the pitch goes down with it.
    pub fn drag_down(&mut self, share: f64) {
        if share != 1.0 && self.playing && !self.is_touched() {
            self.forget_trick();
            self.grip = Some(Grip::Dragging { share });
        } else if share == 1.0 && matches!(self.grip, Some(Grip::Dragging { .. })) {
            self.grip = Some(Grip::Sliding { back: false });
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
        let at = self.reader.as_ref().map_or(0.0, |reader| reader.at);
        let Some(grip) = &mut self.grip else {
            return motor;
        };
        match grip.step(self.speed, motor, at) {
            Move::Speed(speed) => speed,
            Move::Stop => {
                self.playing = false;
                self.grip = None;
                0.0
            }
            Move::Free { back } => {
                self.grip = None;
                self.speed = motor;
                if back {
                    self.return_to_ghost();
                } else if let (Some(lead), true) = (lead, self.sync && self.playing) {
                    self.catch_up(lead);
                }
                motor
            }
        }
    }

    // Sound

    /// Renders one block into `self.block`: the song after gain, bands and filter.
    pub fn render(&mut self, lead: Option<Lead>) {
        let first = self.speed;
        let last = self.steer(lead);
        self.speed = last;
        if self.next_look.is_some() {
            self.change_look();
        }
        let moving = self.playing || self.grip.is_some();
        if moving {
            (self.still, self.hushed) = (0, 0);
        } else {
            self.still = (self.still + BLOCK).min(LONGEST_TAIL);
            if self.is_asleep() {
                return self.sleep();
            }
        }

        let mut block = std::mem::take(&mut self.block);
        block.fill([0.0; 2]);
        let parts = self.glide_parts();
        let has_lag = self.look.as_ref().is_some_and(|look| look.lag > 0);
        let starts = moving && !self.sounding;
        if moving {
            self.pick_mode(last);
            if starts && has_lag {
                self.prime(0);
            }
            if let Some(reader) = &mut self.reader {
                reader.tape.parts = parts;
                reader.render(first, last, self.looped, &mut block);
            }
            if starts && !has_lag {
                rise(&mut block);
            }
        }
        self.sounding = moving;
        self.blend(&mut block);
        let (from, to) = self.gain.glide();
        ramp(&mut block, from, to);
        if let Some(look) = &mut self.look {
            soak(&mut self.soaked, &mut block);
            look.process(&mut block, self.pulse);
        }
        if starts && has_lag {
            rise(&mut block);
        }
        self.undress(&mut block);
        self.shape(&mut block);
        self.block = block;
        self.quieten();
        self.advance_ghost();
        self.look_for_the_end();
    }

    /// Nothing to do, for a deck that has been silent for a while.
    fn sleep(&mut self) {
        self.block.fill([0.0; 2]);
        if std::mem::take(&mut self.rests_later) {
            self.mix.reset();
        }
        let bands = self.bands.iter_mut();
        let knobs = bands.chain(&mut self.parts);
        knobs.for_each(Knob::settle);
        for knob in [&mut self.gain, &mut self.sweep, &mut self.dry] {
            knob.settle();
        }
        self.mix.settle();
        self.surge.settle();
    }

    /// Level of each part at the end of this block.
    fn glide_parts(&mut self) -> [f32; PARTS] {
        let layers = [&mut self.mix, &mut self.surge];
        let mut parts = self.parts.each_mut().map(|part| part.glide().1);
        for layer in layers {
            for (part, more) in parts.iter_mut().zip(&mut layer.parts) {
                *part *= more.glide().1;
            }
        }
        let is_split = self
            .track()
            .is_some_and(|track| track.stems.get().is_some());
        let duck = self.duck();
        if is_split && duck > 0.0 {
            for (n, part) in parts.iter_mut().enumerate() {
                if n != DRUMS {
                    *part *= 1.0 - duck;
                }
            }
        }
        parts
    }

    /// How far everything but the drums is pushed down at the end of this block.
    fn duck(&self) -> f32 {
        let depth = self.mix.pump.set.max(self.surge.pump.set);
        if depth == 0.0 {
            return 0.0;
        }
        let Some(grid) = self.grid() else { return 0.0 };
        let next = self.at() + self.speed * BLOCK as f64 / FRAMES;
        let phase = grid.beat_at(next).rem_euclid(1.0) as f32;
        let open = (phase / 0.62).min(1.0);
        depth * (1.0 - open * open * (3.0 - 2.0 * open))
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
        // All of them may be in use for a moment. Then it goes on as it is for that long.
        if wanted == reader.is_stretched() || (wanted && self.spare.is_empty()) {
            return;
        }
        let (at, heard) = (reader.at, reader.heard);
        if heard || !wanted {
            self.read_from(at);
        }
        if !wanted {
            return;
        }
        if let (Some(reader), Some(stretch)) = (&mut self.reader, self.spare.pop()) {
            reader.stretch(stretch, speed, self.semitones, self.looped);
        }
    }

    fn blend(&mut self, block: &mut [Frame]) {
        let Some(leaving) = &mut self.leaving else {
            return;
        };
        let old = &mut self.old[..block.len()];
        let speed = leaving.speed;
        leaving.reader.render(speed, speed, None, old);
        cross(&mut leaving.done, old, block);
        if leaving.done >= BLEND {
            if let Some(leaving) = self.leaving.take() {
                self.keep(leaving.reader);
            }
        }
    }

    /// Blends the old look into the new one.
    fn undress(&mut self, block: &mut [Frame]) {
        let Some(Undressing { look, song, done }) = &mut self.undressing else {
            return;
        };
        let old = &mut self.old[..block.len()];
        old.fill([0.0; 2]);
        if let Some((reader, speed)) = song {
            reader.render(*speed, *speed, None, old);
        }
        ramp(old, self.gain.set, self.gain.set);
        if let Some(look) = look {
            look.process(old, self.pulse);
        }
        cross(done, old, block);
        if *done >= BLEND {
            if let Some(Undressing { look, song, .. }) = self.undressing.take() {
                if let Some((reader, _)) = song {
                    self.keep(reader);
                }
                if let Some(look) = look {
                    self.bin.put(Waste::Look(look));
                }
            }
        }
    }

    fn shape(&mut self, block: &mut [Frame]) {
        let is_split = self
            .track()
            .is_some_and(|track| track.stems.get().is_some());
        // Without the drums on their own, what lies above the kick has to do.
        let open = if is_split {
            1.0
        } else {
            1.0 - self.duck() * 0.7
        };
        let mut from = [1.0; 3];
        let mut to = [1.0, open, open];
        for bands in [&mut self.bands, &mut self.mix.bands, &mut self.surge.bands] {
            for (band, knob) in bands.iter_mut().enumerate() {
                let (first, last) = knob.glide();
                from[band] *= first;
                to[band] *= last;
            }
        }
        if !is_split {
            for (from, before) in from.iter_mut().zip(self.open) {
                *from *= before;
            }
            self.open = [1.0, open, open];
        }
        self.filter.0.process(block, from, to);
        let mut sweep = (0.0, 0.0);
        for knob in [&mut self.sweep, &mut self.mix.sweep, &mut self.surge.sweep] {
            let (first, last) = knob.glide();
            sweep = (sweep.0 + first, sweep.1 + last);
        }
        let limit = |at: f32| at.clamp(-1.0, 1.0);
        self.filter.1.process(block, limit(sweep.0), limit(sweep.1));

        let mut level = (1.0, 1.0);
        for knob in [&mut self.mix.gain, &mut self.surge.gain] {
            let (first, last) = knob.glide();
            level = (level.0 * first, level.1 * last);
        }
        self.level = level;
        let beat = self.grid().map_or(0.0, |grid| grid.beat_at(self.at()));
        let pace = self.pace().abs().max(0.5);
        self.rack.insert(block, beat, pace);
    }

    /// Follows a fade, and what effects make of a song that stopped.
    fn quieten(&mut self) {
        if let Some((level, step)) = self.fading {
            let next = (level - step).max(0.0);
            self.level = (self.level.0 * level, self.level.1 * next);
            self.fading = Some((next, step));
            if next == 0.0 {
                self.renew();
                self.silence();
                self.pause();
            }
        }
        if self.still == 0 {
            return;
        }
        // The crackle of a record goes on for ever, but not here.
        const FROM: usize = LONGEST_TAIL / 4 * 3;
        let left = LONGEST_TAIL.saturating_sub(self.still.max(FROM)) as f32;
        let gain = left / (LONGEST_TAIL - FROM) as f32;
        let peak = self.block.iter_mut().flatten().fold(0.0f32, |peak, x| {
            *x *= gain;
            peak.max(x.abs())
        });
        self.hushed = if peak < FLOOR { self.hushed + BLOCK } else { 0 };
    }

    fn advance_ghost(&mut self) {
        let Some(ghost) = self.ghost.filter(|_| self.playing) else {
            return;
        };
        let next = ghost + self.target(None) * BLOCK as f64;
        // A hand on a loop comes back into the loop.
        let looped = self.looped.filter(|_| !self.rolling);
        self.ghost = Some(looped.map_or(next, |looped| looped.wrap(next)));
    }

    fn look_for_the_end(&mut self) {
        let Some(reader) = &self.reader else { return };
        let end = reader.tape.track.pcm.frames() as f64;
        if self.playing && self.grip.is_none() && self.heard() >= end {
            self.playing = false;
            self.ended = true;
        }
    }
}

/// Mixes `old`, which leaves, into `block`. `done` counts the frames of the blend.
fn cross(done: &mut usize, old: &[Frame], block: &mut [Frame]) {
    for (new, old) in block.iter_mut().zip(old) {
        let t = (*done as f32 / BLEND as f32).min(1.0);
        for (new, old) in new.iter_mut().zip(old) {
            *new = *new * t + old * (1.0 - t);
        }
        *done += 1;
    }
}

/// Lets a song into a new look softly. A reverb would repeat a sudden start in every reflection.
fn soak(done: &mut usize, block: &mut [Frame]) {
    if *done >= BLEND {
        return;
    }
    for frame in block {
        let t = (*done as f32 / BLEND as f32).min(1.0);
        *frame = frame.map(|sample| sample * t * t * (3.0 - 2.0 * t));
        *done += 1;
    }
}

/// Nothing starts with a click.
fn rise(block: &mut [Frame]) {
    ramp(block, 0.0, 1.0);
}

pub fn ramp(block: &mut [Frame], from: f32, to: f32) {
    let step = (to - from) / block.len() as f32;
    for (n, frame) in block.iter_mut().enumerate() {
        let gain = from + step * n as f32;
        *frame = frame.map(|sample| sample * gain);
    }
}
