//! Runs a [`Rig`] on a thread of its own and brings what it makes to the headphones and to others.

use crate::{
    bin::Waste, deck::Deck, Action, Frame, Look, Rig, Side, State, Track, BLOCK, DECKS, RATE,
};
use std::{
    sync::{
        mpsc::{channel, sync_channel, Receiver, Sender, SyncSender},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread,
    time::{Duration, Instant},
};
use yapdeck_engine::{Feed, Share};
use yapdeck_studio::Pcm;

/// How often the thread looks whether more is needed.
const TICK: Duration = Duration::from_millis(3);
/// Frames that are kept ready for the headphones. More on computers that turn out to need it.
const READY: usize = RATE as usize / 48;
const MOST_READY: usize = RATE as usize / 12;
/// With nothing to play the devices are let go after this long.
const IDLE: Duration = Duration::from_secs(4);
/// How late the mix may be on its way to others, in seconds. They do not see the hands on the decks,
/// so it is worth more that nothing ever breaks up.
const CUSHION: f32 = 0.12;
/// Headphones that take nothing for so long are stuck. No device takes its audio in larger pieces.
const STUCK: Duration = Duration::from_millis(95);
/// Some, such as wireless ones, have to wake up first.
const WAKING: Duration = Duration::from_millis(600);
/// Pieces in which a recording is handed over, in frames.
const PIECE: usize = BLOCK * 64;

/// Opens the ways out. Both are only asked for while something plays.
pub struct Outputs {
    pub ears: Box<dyn Fn() -> Feed + Send>,
    /// Towards the microphone, at this level, and with so many seconds in between.
    #[allow(clippy::type_complexity)]
    pub others: Box<dyn Fn(f32, f32) -> (rtrb::Producer<f32>, Share) + Send>,
}

enum Message {
    Act(Action),
    Load(Side, Arc<Track>),
    Unload(Side),
    /// Decks that were asked for, made where waiting is allowed.
    Decks(Vec<Deck>),
    Wear(Side, Option<Box<Look>>),
    PlayMashup(Arc<Pcm>, f64),
    PauseMashup(bool),
    StopMashup,
    Pad {
        pad: String,
        pcm: Arc<Pcm>,
        gain: f32,
        on_beat: bool,
    },
    Others(Option<f32>),
    Record(Option<Sender<Vec<Frame>>>),
    Stop,
}

/// The decks as the rest of the program sees them. Nothing here waits for the sound.
pub struct Desk {
    inbox: Sender<Message>,
    state: Arc<Mutex<State>>,
}

impl Desk {
    pub fn new(outputs: Outputs) -> Self {
        let (inbox, messages) = channel();
        let mut rig = Rig::new();
        let state = Arc::new(Mutex::new(rig.state()));
        let (bin, rubbish) = sync_channel::<Waste>(64);
        thread::Builder::new()
            .name("decks-bin".into())
            .spawn(move || rubbish.into_iter().for_each(drop))
            .expect("the system can start a thread");
        let work = Work {
            rig,
            bin,
            messages,
            state: state.clone(),
            outputs,
            level: None,
            ears: None,
            others: None,
            pace: Pace::new(Instant::now()),
            tape: None,
            piece: Vec::new(),
        };
        thread::Builder::new()
            .name("decks".into())
            .spawn(move || work.run())
            .expect("the system can start a thread");
        Self { inbox, state }
    }

    // A send fails only while the program ends.
    fn tell(&self, message: Message) {
        let _ = self.inbox.send(message);
    }

    pub fn act(&self, action: Action) {
        if matches!(action, Action::Decks { count } if count > 2) && self.peek().count < DECKS {
            self.tell(Message::Decks(Rig::two_decks()));
        }
        self.tell(Message::Act(action));
    }

    pub fn load(&self, deck: Side, track: Arc<Track>) {
        self.tell(Message::Load(deck, track));
    }

    /// Fades out in a moment and empties the deck.
    pub fn unload(&self, deck: Side) {
        self.tell(Message::Unload(deck));
    }

    /// Puts a look on a deck, or takes it off.
    pub fn wear(&self, deck: Side, look: Option<Look>) {
        self.tell(Message::Wear(deck, look.map(Box::new)));
    }

    /// Plays a finished recording on the same way as the decks, from a moment on, in seconds. The
    /// decks fade out. If it plays already, it only goes there.
    pub fn play_mashup(&self, pcm: Arc<Pcm>, at: f64) {
        self.tell(Message::PlayMashup(pcm, at));
    }

    pub fn pause_mashup(&self, paused: bool) {
        self.tell(Message::PauseMashup(paused));
    }

    /// Ends it and closes its file soon after.
    pub fn stop_mashup(&self) {
        self.tell(Message::StopMashup);
    }

    pub fn play_pad(&self, pad: String, pcm: Arc<Pcm>, gain: f32, on_beat: bool) {
        self.tell(Message::Pad {
            pad,
            pcm,
            gain,
            on_beat,
        });
    }

    /// Lets others hear the mix at this level, or not at all.
    pub fn set_others(&self, level: Option<f32>) {
        self.tell(Message::Others(level));
    }

    /// Everything that is played from now on, in pieces, until recording stops or starts anew.
    pub fn record(&self) -> Receiver<Vec<Frame>> {
        let (tx, rx) = channel();
        self.tell(Message::Record(Some(tx)));
        rx
    }

    pub fn stop_recording(&self) {
        self.tell(Message::Record(None));
    }

    /// Silence, at once.
    pub fn stop(&self) {
        self.tell(Message::Stop);
    }

    /// How everything stands, with the loudest moments since the last time somebody asked.
    pub fn state(&self) -> State {
        let mut state = lock(&self.state);
        let answer = state.clone();
        state.level = 0.0;
        state.decks.iter_mut().for_each(|deck| deck.level = 0.0);
        answer
    }

    /// The same without a new measurement of the levels.
    pub fn peek(&self) -> State {
        lock(&self.state).clone()
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Decides how much is made. The headphones set the pace. While they are stuck or missing, the clock
/// does, so that a hiccup there is nothing that others hear.
struct Pace {
    /// Frames to keep ready for the headphones.
    ready: usize,
    /// Frames that waited for them after the last look.
    left: usize,
    /// When they took something for the last time, or began to wait.
    pulled: Instant,
    awake: bool,
    /// Going by the clock: since when, and frames made since.
    clock: Option<(Instant, usize)>,
}

/// What is to be made now.
#[derive(Debug, PartialEq)]
struct Need {
    blocks: usize,
    for_ears: bool,
}

impl Pace {
    fn new(now: Instant) -> Self {
        Self {
            ready: READY,
            left: 0,
            pulled: now,
            awake: false,
            clock: None,
        }
    }

    /// Nothing plays any more.
    fn rest(&mut self, now: Instant) {
        *self = Self {
            ready: self.ready,
            ..Self::new(now)
        };
    }

    /// `waiting` are the frames that the headphones have yet to take, if there are any headphones.
    /// `is_heard` tells whether anybody else depends on the mix.
    fn next(&mut self, waiting: Option<usize>, is_heard: bool, now: Instant) -> Need {
        let Some(waiting) = waiting else {
            (self.left, self.pulled, self.awake) = (0, now, false);
            return self.by_clock(now);
        };
        if waiting < self.left {
            self.awake = true;
        }
        if waiting < self.left || self.left == 0 {
            self.pulled = now;
        }
        let patience = if self.awake { STUCK } else { WAKING };
        if is_heard && now.duration_since(self.pulled) > patience {
            // What was made ahead for the headphones went out to the others as well.
            let missed = (self.pulled, self.left);
            self.clock
                .get_or_insert(if self.awake { missed } else { (now, 0) });
            return self.by_clock(now);
        }
        // Without a clock it was already playing here, and ran dry.
        if waiting == 0 && self.clock.is_none() {
            self.ready = (self.ready + BLOCK * 2).min(MOST_READY);
        }
        self.clock = None;
        let blocks = self.ready.saturating_sub(waiting).div_ceil(BLOCK);
        self.left = waiting + blocks * BLOCK;
        Need {
            blocks,
            for_ears: true,
        }
    }

    fn by_clock(&mut self, now: Instant) -> Need {
        let (since, made) = self.clock.get_or_insert((now, 0));
        let due = (now.duration_since(*since).as_secs_f64() * f64::from(RATE)) as usize;
        let blocks = due.saturating_sub(*made) / BLOCK;
        *made += blocks * BLOCK;
        Need {
            // After the computer slept, there is nothing to catch up with.
            blocks: blocks.min(RATE as usize / 4 / BLOCK),
            for_ears: false,
        }
    }
}

struct Work {
    rig: Rig,
    /// Somebody takes apart what lands here.
    bin: SyncSender<Waste>,
    messages: Receiver<Message>,
    state: Arc<Mutex<State>>,
    outputs: Outputs,
    level: Option<f32>,
    ears: Option<Feed>,
    others: Option<(rtrb::Producer<f32>, Share)>,
    pace: Pace,
    tape: Option<Sender<Vec<Frame>>>,
    piece: Vec<Frame>,
}

impl Work {
    fn run(mut self) {
        yapdeck_dsp::prepare_thread();
        yapdeck_engine::work_in_time();
        let mut quiet_since = Instant::now();
        let mut shown = Instant::now();
        loop {
            // Asleep until somebody wants something. While it lay down, it may have begun to play.
            if self.ears.is_none() && !self.rig.is_busy() {
                match self.messages.recv() {
                    Ok(message) => self.receive(message),
                    Err(_) => return,
                }
            }
            loop {
                match self.messages.try_recv() {
                    Ok(message) => self.receive(message),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
                }
            }
            if self.rig.is_busy() {
                quiet_since = Instant::now();
            } else if self.ears.is_none() || quiet_since.elapsed() > IDLE {
                self.rest();
                continue;
            }
            self.open();
            let late = self.fill();
            self.clear_up();
            if shown.elapsed() > Duration::from_millis(12) {
                shown = Instant::now();
                self.show(late);
            }
            thread::sleep(TICK);
        }
    }

    fn receive(&mut self, message: Message) {
        match message {
            Message::Act(action) => self.rig.act(action),
            Message::Load(deck, track) => self.rig.load(deck, track),
            Message::Unload(deck) => self.rig.unload(deck),
            Message::Decks(decks) => self.rig.add_decks(decks),
            Message::Wear(deck, look) => self.rig.wear(deck, look),
            Message::PlayMashup(pcm, at) => self.rig.play_mashup(pcm, at),
            Message::PauseMashup(paused) => self.rig.pause_mashup(paused),
            Message::StopMashup => self.rig.stop_mashup(),
            Message::Pad {
                pad,
                pcm,
                gain,
                on_beat,
            } => self.rig.play_pad(pad, pcm, gain, on_beat),
            Message::Others(level) => {
                self.level = level;
                match (level, &self.others) {
                    (Some(level), Some((_, share))) => share.set_gain(level),
                    (None, _) => self.others = None,
                    _ => {}
                }
            }
            Message::Record(tape) => {
                self.hand_over_piece();
                self.tape = tape;
            }
            Message::Stop => self.rig.stop(),
        }
    }

    /// Lets go of the devices and shows how things stand.
    fn rest(&mut self) {
        // The mix may have been told to change something without playing anything.
        let mut silence = [[0.0; 2]; BLOCK];
        self.rig.render(&mut silence, &mut [[0.0; 2]; BLOCK]);
        self.clear_up();
        self.hand_over_piece();
        self.ears = None;
        self.others = None;
        self.pace.rest(Instant::now());
        self.show(0.0);
    }

    fn open(&mut self) {
        if self.ears.is_none() {
            self.ears = Some((self.outputs.ears)());
        }
        if let (Some(level), None) = (self.level, &self.others) {
            self.others = Some((self.outputs.others)(level, CUSHION));
        }
    }

    /// Makes what is needed. Returns how many seconds later the last of it is heard.
    fn fill(&mut self) -> f64 {
        let waiting = self.ears.as_ref().and_then(Feed::waiting);
        let is_heard = self.others.is_some() || self.tape.is_some();
        let need = self.pace.next(waiting, is_heard, Instant::now());
        for _ in 0..need.blocks {
            self.make(need.for_ears);
        }
        let queued = waiting.unwrap_or(0) + need.blocks * BLOCK;
        if need.for_ears {
            queued as f64 / f64::from(RATE)
        } else {
            0.0
        }
    }

    fn make(&mut self, for_ears: bool) {
        let mut main = [[0.0; 2]; BLOCK];
        let mut ears = [[0.0; 2]; BLOCK];
        self.rig.render(&mut main, &mut ears);
        if let Some(feed) = self.ears.as_ref().filter(|_| for_ears) {
            feed.write(&ears);
        }
        if let Some((ring, _)) = &mut self.others {
            let count = ring.slots().min(BLOCK);
            if let Ok(chunk) = ring.write_chunk_uninit(count) {
                chunk.fill_from_iter(main.iter().map(|frame| (frame[0] + frame[1]) / 2.0));
            }
        }
        if self.tape.is_some() {
            self.piece.extend_from_slice(&main);
            if self.piece.len() >= PIECE {
                self.hand_over_piece();
            }
        }
    }

    fn clear_up(&mut self) {
        for waste in self.rig.waste() {
            // Full only if somebody loads songs faster than files can be closed.
            let _ = self.bin.try_send(waste);
        }
    }

    fn hand_over_piece(&mut self) {
        let Some(tape) = &self.tape else { return };
        if self.piece.is_empty() {
            return;
        }
        let next = Vec::with_capacity(PIECE);
        if tape.send(std::mem::replace(&mut self.piece, next)).is_err() {
            self.tape = None;
        }
    }

    fn show(&mut self, late: f64) {
        let mut next = self.rig.state();
        next.late = late;
        let mut state = lock(&self.state);
        next.level = next.level.max(state.level);
        for (new, old) in next.decks.iter_mut().zip(&state.decks) {
            new.level = new.level.max(old.level);
        }
        *state = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a pace against headphones that take 480 frames each 10 ms, but only while `pulls` says
    /// so. Returns the frames made for others, and the most they were ever behind the time.
    fn run(ms: u64, pulls: impl Fn(u64) -> bool) -> (usize, i64) {
        let begin = Instant::now();
        let mut pace = Pace::new(begin);
        let (mut waiting, mut made, mut behind) = (0usize, 0usize, 0i64);
        for ms in (0..ms).step_by(2) {
            if ms % 10 == 0 && ms > 0 && pulls(ms) {
                waiting = waiting.saturating_sub(480);
            }
            let need = pace.next(Some(waiting), true, begin + Duration::from_millis(ms));
            made += need.blocks * BLOCK;
            if need.for_ears {
                waiting += need.blocks * BLOCK;
            }
            behind = behind.max(ms as i64 * 48 - made as i64);
        }
        (made, behind)
    }

    #[test]
    fn others_do_not_notice_when_the_headphones_are_stuck() {
        let cushion = (CUSHION * RATE) as i64;
        let (made, behind) = run(3000, |_| true);
        assert!((made as i64 - 144_000).abs() < 2500 && behind < 700);
        let (made, behind) = run(3000, |ms| !(1000..1800).contains(&ms));
        assert!((made as i64 - 144_000).abs() < 6000, "{made}");
        assert!(behind < cushion, "{behind}");
    }

    #[test]
    fn headphones_get_a_moment_to_wake_up() {
        let made = |ms| run(ms, |ms| ms > 2000).0;
        assert_eq!(made(500), run(20, |_| false).0);
        assert!((made(1600) as i64 - 48_000).abs() < 2500);
    }

    #[test]
    fn nobody_waits_for_a_mix_that_only_the_headphones_play() {
        let begin = Instant::now();
        let mut pace = Pace::new(begin);
        let first = pace.next(Some(0), false, begin);
        assert!(first.for_ears && first.blocks > 0);
        let waiting = Some(first.blocks * BLOCK);
        let later = pace.next(waiting, false, begin + Duration::from_secs(5));
        assert_eq!((later.blocks, later.for_ears), (0, true));
    }
}
