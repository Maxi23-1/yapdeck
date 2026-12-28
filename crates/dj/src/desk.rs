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
/// Pieces in which a recording is handed over, in frames.
const PIECE: usize = BLOCK * 64;

/// Opens the ways out. Both are only asked for while something plays.
pub struct Outputs {
    pub ears: Box<dyn Fn() -> Feed + Send>,
    /// Towards the microphone, at this level.
    #[allow(clippy::type_complexity)]
    pub others: Box<dyn Fn(f32) -> (rtrb::Producer<f32>, Share) + Send>,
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
            ready: READY,
            clock: None,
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
    ready: usize,
    /// Goes on without headphones, by the clock: since when, and frames made since.
    clock: Option<(Instant, usize)>,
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
        self.clock = None;
        self.show(0.0);
    }

    fn open(&mut self) {
        if self.ears.is_none() {
            self.ears = Some((self.outputs.ears)());
        }
        if let (Some(level), None) = (self.level, &self.others) {
            self.others = Some((self.outputs.others)(level));
        }
    }

    /// Makes what is needed. Returns how many seconds later the last of it is heard.
    fn fill(&mut self) -> f64 {
        let waiting = self.ears.as_ref().and_then(Feed::waiting);
        let Some(waiting) = waiting else {
            // No headphones, but others may listen, and the song goes on.
            let (since, made) = self.clock.get_or_insert((Instant::now(), 0));
            let due = (since.elapsed().as_secs_f32() * RATE) as usize;
            let blocks = due.saturating_sub(*made) / BLOCK;
            *made += blocks * BLOCK;
            // After the computer slept, there is nothing to catch up with.
            for _ in 0..blocks.min(RATE as usize / 4 / BLOCK) {
                self.make();
            }
            return 0.0;
        };
        // Without a clock it was already playing here, and ran dry.
        if waiting == 0 && self.clock.is_none() {
            self.ready = (self.ready + BLOCK * 2).min(MOST_READY);
        }
        self.clock = None;
        let blocks = self.ready.saturating_sub(waiting).div_ceil(BLOCK);
        for _ in 0..blocks {
            self.make();
        }
        (waiting + blocks * BLOCK) as f64 / f64::from(RATE)
    }

    fn make(&mut self) {
        let mut main = [[0.0; 2]; BLOCK];
        let mut ears = [[0.0; 2]; BLOCK];
        self.rig.render(&mut main, &mut ears);
        if let Some(feed) = &self.ears {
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
