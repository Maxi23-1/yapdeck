//! What other people hear: your voice without noise and through the effect chain, plus the sounds you play.
//!
//! One thread does this whatever the route. It sleeps until there is something to do, then follows
//! the microphone's own clock: for every block of microphone audio it produces one block back.

use crate::{
    devices::{self, Direction, OpenStream},
    noise::{NoiseFilter, NoiseSettings},
    outlet::{AtomicF32, LiveFeed, Outlet, Voice},
    priority,
    resample::{convert, Resampler},
    soft_clip, Limiter, Meters, Route, RATE,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    sync::{
        atomic::Ordering::*,
        mpsc::{Receiver, RecvTimeoutError, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};
use yapdeck_dsp::{Chain, EffectConfig};

/// Audio is handled in pieces of at most this many frames.
const MAX_BLOCK: usize = 1024;
const RETRY: Duration = Duration::from_secs(2);

pub enum MicMessage {
    Play(Voice),
    /// Effects for the live voice, or none to leave it alone.
    SetVoice(Option<Vec<EffectConfig>>),
    SetParam(usize, String, f32),
    SetEffectEnabled(usize, bool),
    Settings(MicSettings),
    /// A filter for the mode in the settings, ready to be used.
    Noise(Box<NoiseFilter>),
    /// Where to send a copy of the finished voice, for "hear myself".
    HearSelf(bool),
    /// Keep the microphone open just to show its level.
    Watch(bool),
    /// Collect the finished voice, at [`RATE`], until the sender is replaced or dropped.
    Record(Option<std::sync::mpsc::Sender<Vec<f32>>>),
    /// Adds what a program plays, as mono at [`RATE`], until [`MicMessage::Unshare`].
    Share(u64, Consumer<f32>, Arc<AtomicF32>),
    Unshare(u64),
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MicSettings {
    pub input: Option<String>,
    pub route: Route,
    /// Level of your voice. 1.0 is what the microphone gives.
    pub voice_gain: f32,
    /// Silence your voice while a sound is playing.
    pub mute_while_playing: bool,
    /// How far sounds drop while you talk, as a linear gain. 1.0 leaves them alone.
    pub duck: f32,
    pub noise: NoiseSettings,
}

/// Announces the ring that carries your own voice to the monitor.
pub type OwnVoice = Box<dyn Fn(Option<Consumer<f32>>, u32) + Send>;

pub struct MicThread {
    pub inbox: Receiver<MicMessage>,
    pub meters: Arc<Meters>,
    pub own_voice: OwnVoice,
    pub settings: MicSettings,
}

/// What a block turns the microphone into.
enum Output {
    /// Your voice is untouched; only sounds are added, and it is kept at this level.
    Add(f32),
    Replace,
}

impl MicThread {
    pub fn run(self) {
        yapdeck_dsp::prepare_thread();
        priority::raise();
        let mut state = State {
            mixer: Mixer::new(self.meters.clone()),
            port: None,
            port_failed: None,
            hear_self: false,
            watch: false,
            meters: self.meters,
            own_voice: self.own_voice,
            settings: self.settings,
        };
        loop {
            let wait = if state.is_needed() {
                state.step()
            } else {
                state.rest();
                Duration::from_secs(3600)
            };
            match self.inbox.recv_timeout(wait) {
                Ok(message) => {
                    if !state.receive(message) {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            loop {
                match self.inbox.try_recv() {
                    Ok(message) => {
                        if !state.receive(message) {
                            return;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
        }
    }
}

struct State {
    mixer: Mixer,
    port: Option<Port>,
    port_failed: Option<Instant>,
    hear_self: bool,
    watch: bool,
    meters: Arc<Meters>,
    own_voice: OwnVoice,
    settings: MicSettings,
}

impl State {
    /// Returns false when the thread should end.
    fn receive(&mut self, message: MicMessage) -> bool {
        match message {
            MicMessage::Play(voice) => self.mixer.outlet.add(voice),
            MicMessage::SetVoice(chain) => self.mixer.set_effects(chain),
            MicMessage::SetParam(effect, param, value) => {
                self.mixer.set_param(effect, &param, value)
            }
            MicMessage::SetEffectEnabled(effect, on) => self.mixer.set_enabled(effect, on),
            MicMessage::Settings(settings) => {
                let reopen = (&settings.input, &settings.route)
                    != (&self.settings.input, &self.settings.route);
                self.settings = settings;
                self.mixer.keep_noise_filter(&self.settings.noise);
                if reopen {
                    self.close();
                    self.port_failed = None;
                }
            }
            MicMessage::Noise(filter) => {
                self.mixer.set_noise_filter(filter);
                // Another mode may have been picked while this one was loading.
                self.mixer.keep_noise_filter(&self.settings.noise);
            }
            MicMessage::HearSelf(on) => {
                self.hear_self = on;
                // The port decides whether it must listen to the microphone itself.
                self.close();
            }
            MicMessage::Watch(on) => {
                if on != self.watch {
                    self.watch = on;
                    self.close();
                }
            }
            MicMessage::Record(sink) => {
                let rate = self.mixer.rate;
                self.mixer.recorder = sink.map(|sink| Recorder::new(sink, rate));
                self.close();
            }
            MicMessage::Share(id, ring, gain) => self.mixer.shared.push(Shared {
                id,
                feed: LiveFeed::new(ring, RATE, self.mixer.rate, SHARED_DELAY),
                gain,
            }),
            MicMessage::Unshare(id) => self.mixer.shared.retain(|shared| shared.id != id),
            MicMessage::Quit => {
                self.close();
                return false;
            }
        }
        true
    }

    fn listens(&self) -> bool {
        self.hear_self || self.watch || self.mixer.recorder.is_some()
    }

    fn is_needed(&self) -> bool {
        self.mixer.effects.is_some()
            || self.mixer.noise.is_some()
            || !self.mixer.outlet.is_silent()
            || !self.mixer.shared.is_empty()
            || self.listens()
            || self.settings.voice_gain != 1.0
            // Nothing else carries your voice to a virtual microphone.
            || matches!(self.settings.route, Route::Virtual(_))
    }

    fn rest(&mut self) {
        match &mut self.port {
            // The shared-memory port costs nothing while it waits.
            #[cfg(windows)]
            Some(Port::Direct(port)) => port.pass(),
            _ => self.close(),
        }
        self.meters.capturing.store(false, Relaxed);
    }

    fn close(&mut self) {
        #[cfg(windows)]
        if let Some(Port::Direct(port)) = &mut self.port {
            port.pass();
        }
        if self.port.take().is_some() {
            (self.own_voice)(None, 0);
            self.mixer.own = None;
        }
    }

    /// Does all the work that is ready and says how long to sleep.
    fn step(&mut self) -> Duration {
        if self.port.as_ref().is_some_and(Port::is_lost) {
            self.close();
        }
        if self.port.is_none() {
            if self.port_failed.is_some_and(|at| at.elapsed() < RETRY) {
                return Duration::from_millis(200);
            }
            self.port = Port::open(&self.settings, self.listens());
            self.port_failed = self.port.is_none().then(Instant::now);
        }
        let Some(port) = &mut self.port else {
            self.meters.capturing.store(false, Relaxed);
            return Duration::from_millis(200);
        };
        let (rate, fresh) = match port.poll() {
            Poll::Ready { rate, fresh } => (rate, fresh),
            Poll::Wait(wait) => {
                if wait >= Duration::from_millis(20) {
                    self.meters.capturing.store(false, Relaxed);
                }
                return wait;
            }
        };
        self.meters.capturing.store(true, Relaxed);
        if fresh {
            self.mixer.outlet.skip_backlog();
        }
        self.mixer.set_rate(rate);
        if self.hear_self && self.mixer.own.is_none() {
            let (tx, rx) = RingBuffer::new(rate as usize / 4);
            self.mixer.own = Some(tx);
            (self.own_voice)(Some(rx), rate);
        }

        let mut voice = [0.0; MAX_BLOCK];
        let mut out = [0.0; MAX_BLOCK];
        let mut frames = 0;
        loop {
            let count = port.read(&mut voice);
            if count == 0 {
                break;
            }
            let output = self
                .mixer
                .process(&mut voice[..count], &mut out[..count], &self.settings);
            port.write(&out[..count], output);
            frames += count;
        }
        port.wait_after(frames, rate)
    }
}

/// Queue kept for a program's audio, in seconds. Windows delivers it every 10 ms.
const SHARED_DELAY: f32 = 0.025;

/// A program whose audio goes out with your voice.
struct Shared {
    id: u64,
    feed: LiveFeed,
    gain: Arc<AtomicF32>,
}

/// Whoever records the finished voice. The microphone's rate can change on the way, when another
/// program starts to use it.
struct Recorder {
    sink: std::sync::mpsc::Sender<Vec<f32>>,
    resampler: Option<Resampler<1>>,
}

impl Recorder {
    fn new(sink: std::sync::mpsc::Sender<Vec<f32>>, rate: u32) -> Self {
        let mut recorder = Self {
            sink,
            resampler: None,
        };
        recorder.set_rate(rate);
        recorder
    }

    fn set_rate(&mut self, rate: u32) {
        self.resampler = (rate != RATE).then(|| Resampler::new(rate as f64, RATE as f64));
    }

    /// False once nobody listens any more.
    fn take(&mut self, voice: &[f32]) -> bool {
        let audio = match &mut self.resampler {
            None => voice.to_vec(),
            Some(resampler) => {
                let mut audio = Vec::with_capacity(voice.len() * 2);
                convert(resampler, voice, &mut audio);
                audio
            }
        };
        self.sink.send(audio).is_ok()
    }
}

/// Turns blocks of microphone audio into blocks for the listener.
struct Mixer {
    outlet: Outlet,
    shared: Vec<Shared>,
    noise: Option<Box<NoiseFilter>>,
    limiter: Limiter,
    effects: Option<Vec<EffectConfig>>,
    chain: Option<Chain>,
    /// The chain being replaced, kept for the length of a crossfade.
    old_chain: Option<Chain>,
    crossfade: f32,
    rate: u32,
    own: Option<Producer<f32>>,
    recorder: Option<Recorder>,
    sounds: Vec<f32>,
    resampler: Option<Resampler<2>>,
    chunk: [f32; 128],
    position: usize,
    speech: f32,
    sound_gain: f32,
    voice_gain: f32,
    meters: Arc<Meters>,
}

impl Mixer {
    fn new(meters: Arc<Meters>) -> Self {
        Self {
            outlet: Outlet::new(),
            shared: Vec::new(),
            noise: None,
            limiter: Limiter::new(RATE),
            effects: None,
            chain: None,
            old_chain: None,
            crossfade: 1.0,
            rate: RATE,
            own: None,
            recorder: None,
            sounds: vec![0.0; MAX_BLOCK * 2],
            resampler: None,
            chunk: [0.0; 128],
            position: 128,
            speech: 0.0,
            sound_gain: 1.0,
            voice_gain: 1.0,
            meters,
        }
    }

    fn set_rate(&mut self, rate: u32) {
        if rate == self.rate {
            return;
        }
        self.rate = rate;
        self.limiter = Limiter::new(rate);
        for shared in &mut self.shared {
            shared.feed.set_rates(RATE, rate);
        }
        if let Some(noise) = &mut self.noise {
            noise.set_rate(rate);
        }
        if let Some(recorder) = &mut self.recorder {
            recorder.set_rate(rate);
        }
        self.resampler = (rate != RATE).then(|| Resampler::new(RATE as f64, rate as f64));
        self.old_chain = None;
        self.chain = self.build();
        self.measure_delay();
    }

    fn set_noise_filter(&mut self, mut filter: Box<NoiseFilter>) {
        filter.set_rate(self.rate);
        self.noise = Some(filter);
        self.measure_delay();
    }

    /// Drops the filter, and the memory it takes, if it is not the one in the settings.
    fn keep_noise_filter(&mut self, settings: &NoiseSettings) {
        let mode = self.noise.as_ref().map(|filter| filter.mode());
        if mode.is_some() && mode != settings.mode {
            self.noise = None;
            self.measure_delay();
        }
    }

    fn measure_delay(&self) {
        let effects = self.chain.as_ref().map_or(0, Chain::latency);
        let noise = self.noise.as_ref().map_or(0, |filter| filter.latency());
        self.meters
            .effect_delay
            .set((effects + noise) as f32 / self.rate as f32);
    }

    fn build(&self) -> Option<Chain> {
        let effects = self.effects.as_ref()?;
        Some(Chain::new(self.rate as f32, effects))
    }

    fn set_effects(&mut self, effects: Option<Vec<EffectConfig>>) {
        self.effects = effects;
        self.old_chain = self.chain.take();
        self.chain = self.build();
        self.crossfade = 0.0;
        self.measure_delay();
    }

    fn set_param(&mut self, effect: usize, param: &str, value: f32) {
        if let Some(chain) = &mut self.chain {
            chain.set_param(effect, param, value);
        }
        if let Some(config) = self.effects.as_mut().and_then(|e| e.get_mut(effect)) {
            config.params.insert(param.to_owned(), value);
        }
    }

    fn set_enabled(&mut self, effect: usize, on: bool) {
        if let Some(chain) = &mut self.chain {
            chain.set_enabled(effect, on);
        }
        if let Some(config) = self.effects.as_mut().and_then(|e| e.get_mut(effect)) {
            config.enabled = on;
        }
        self.measure_delay();
    }

    /// `voice` holds the microphone and is overwritten. `out` receives what to send.
    fn process(&mut self, voice: &mut [f32], out: &mut [f32], settings: &MicSettings) -> Output {
        let count = voice.len();
        self.meters.mic.raise(peak(voice));
        if let Some(noise) = &mut self.noise {
            noise.process(voice, &settings.noise);
        }
        let level = peak(voice);
        // Falls slowly, so short pauses between words do not let the sounds jump back up.
        self.speech = level.max(self.speech * (1.0 - count as f32 / self.rate as f32 / 0.4));

        self.run_effects(voice);
        let playing = !self.outlet.is_silent();
        self.fetch_sounds(count);

        let quiet = settings.mute_while_playing && playing;
        let voice_target = if quiet { 0.0 } else { settings.voice_gain };
        let sound_target = if self.speech > 0.02 {
            settings.duck
        } else {
            1.0
        };
        let glide = crate::outlet::glide_for(0.08);
        let replace = self.effects.is_some() || self.noise.is_some();
        let mut shared = [0.0; MAX_BLOCK];
        for source in &mut self.shared {
            let gain = source.gain.get();
            source
                .feed
                .pull(count, |n, [sample]| shared[n] += sample * gain);
        }
        for (n, to) in out.iter_mut().enumerate() {
            self.voice_gain += (voice_target - self.voice_gain) * glide;
            self.sound_gain += (sound_target - self.sound_gain) * glide;
            let sound = (self.sounds[n * 2] + self.sounds[n * 2 + 1]) * 0.5 * self.sound_gain;
            let sound = self.limiter.mono(sound + shared[n]);
            voice[n] *= self.voice_gain;
            *to = soft_clip(if replace { voice[n] + sound } else { sound });
        }

        self.meters.voice.raise(peak(voice));
        if let Some(own) = &mut self.own {
            for sample in voice.iter() {
                let _ = own.push(*sample);
            }
        }
        if self.recorder.as_mut().is_some_and(|it| !it.take(voice)) {
            self.recorder = None;
        }
        if replace {
            Output::Replace
        } else {
            Output::Add(voice_target)
        }
    }

    fn run_effects(&mut self, voice: &mut [f32]) {
        if self.crossfade >= 1.0 {
            if let Some(chain) = &mut self.chain {
                chain.process(voice);
            }
            return;
        }
        let mut before = [0.0; MAX_BLOCK];
        let before = &mut before[..voice.len()];
        before.copy_from_slice(voice);
        if let Some(old) = &mut self.old_chain {
            old.process(before);
        }
        if let Some(chain) = &mut self.chain {
            chain.process(voice);
        }
        let step = 1.0 / (0.04 * self.rate as f32);
        for (new, old) in voice.iter_mut().zip(before) {
            self.crossfade = (self.crossfade + step).min(1.0);
            *new = *new * self.crossfade + *old * (1.0 - self.crossfade);
        }
        if self.crossfade >= 1.0 {
            self.old_chain = None;
        }
    }

    /// Fills `self.sounds` with `frames` stereo frames at the microphone's rate.
    fn fetch_sounds(&mut self, frames: usize) {
        let sounds = &mut self.sounds[..frames * 2];
        sounds.fill(0.0);
        match &mut self.resampler {
            None => self.outlet.mix(sounds, drop),
            Some(resampler) => {
                for frame in sounds.as_chunks_mut::<2>().0 {
                    while resampler.hungry() {
                        if self.position == self.chunk.len() {
                            self.chunk.fill(0.0);
                            self.outlet.mix(&mut self.chunk, drop);
                            self.position = 0;
                        }
                        let at = self.position;
                        resampler.push([self.chunk[at], self.chunk[at + 1]]);
                        self.position += 2;
                    }
                    frame.copy_from_slice(&resampler.pop());
                }
            }
        }
        self.meters.sounds.raise(peak(sounds));
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |peak, s| peak.max(s.abs()))
}

enum Poll {
    /// `fresh` marks the first block of a new recording.
    Ready {
        rate: u32,
        fresh: bool,
    },
    Wait(Duration),
}

/// Where microphone audio comes from and where the result goes.
enum Port {
    #[cfg(windows)]
    Direct(direct::Direct),
    Capture(Capture),
}

impl Port {
    fn open(settings: &MicSettings, listens: bool) -> Option<Self> {
        match &settings.route {
            #[cfg(windows)]
            Route::Direct => {
                // Nobody may be recording right now. Opening the microphone ourselves makes
                // Windows run the component, so there is something to hear or show. If it does not
                // run even then, what we record ourselves is used.
                let own = listens.then(|| Capture::open(settings, None)).flatten();
                if listens && own.is_none() {
                    return None;
                }
                Some(Port::Direct(direct::Direct::new(own)))
            }
            Route::Virtual(output) => {
                Capture::open(settings, Some(output.as_str())).map(Port::Capture)
            }
            _ if listens => Capture::open(settings, None).map(Port::Capture),
            _ => None,
        }
    }

    fn is_lost(&self) -> bool {
        match self {
            #[cfg(windows)]
            Port::Direct(port) => port.is_lost(),
            Port::Capture(port) => port.is_lost(),
        }
    }

    fn poll(&mut self) -> Poll {
        match self {
            #[cfg(windows)]
            Port::Direct(port) => port.poll(),
            Port::Capture(port) => port.poll(),
        }
    }

    fn read(&mut self, out: &mut [f32]) -> usize {
        match self {
            #[cfg(windows)]
            Port::Direct(port) => port.read(out),
            Port::Capture(port) => port.read(out),
        }
    }

    fn write(&mut self, samples: &[f32], output: Output) {
        match self {
            #[cfg(windows)]
            Port::Direct(port) => port.write(samples, output),
            Port::Capture(port) => port.write(samples, output),
        }
    }

    /// Sleeps through most of the next block, then checks often for its arrival.
    fn wait_after(&self, frames: usize, rate: u32) -> Duration {
        let block = Duration::from_secs_f32(frames as f32 / rate as f32);
        (block * 6 / 10).clamp(Duration::from_millis(1), Duration::from_millis(12))
    }
}

/// Plain recording, with the result going to a virtual cable or nowhere.
struct Capture {
    source: Source,
    /// Kept in `Output::Add`, where the voice itself still has to be sent along.
    dry: Vec<f32>,
    cable: Option<(OpenStream, Producer<f32>)>,
    fresh: bool,
}

enum Source {
    Microphone(OpenStream, Consumer<f32>),
    /// Without a microphone, silence in real time, so that sounds still reach the cable.
    Nothing {
        since: Instant,
        given: usize,
    },
}

impl Source {
    fn microphone(settings: &MicSettings) -> Option<Self> {
        let device = devices::find(settings.input.as_deref(), Direction::Input)?;
        let mut ring = None;
        let stream = devices::open_input(&device, |rate| {
            let (tx, rx) = RingBuffer::new(rate as usize / 2);
            ring = Some(rx);
            tx
        })
        .ok()?;
        Some(Self::Microphone(stream, ring?))
    }

    fn rate(&self) -> u32 {
        match self {
            Self::Microphone(stream, _) => stream.rate,
            Self::Nothing { .. } => RATE,
        }
    }

    fn available(&self) -> usize {
        match self {
            Self::Microphone(_, ring) => ring.slots(),
            Self::Nothing { since, given } => {
                let due = (since.elapsed().as_secs_f64() * RATE as f64) as usize;
                // After a pause of the whole computer there is nothing to catch up with.
                due.saturating_sub(*given).min(RATE as usize / 10)
            }
        }
    }

    fn read(&mut self, out: &mut [f32]) {
        match self {
            Self::Microphone(_, ring) => out
                .iter_mut()
                .for_each(|sample| *sample = ring.pop().unwrap_or(0.0)),
            Self::Nothing { given, .. } => {
                out.fill(0.0);
                *given += out.len();
            }
        }
    }
}

impl Capture {
    fn open(settings: &MicSettings, cable: Option<&str>) -> Option<Self> {
        let mut source = Source::microphone(settings);
        if cable.is_some() {
            source = source.or(Some(Source::Nothing {
                since: Instant::now(),
                given: 0,
            }));
        }
        let source = source?;
        let cable = match cable {
            None => None,
            Some(id) => {
                let device = devices::find(Some(id), Direction::Output)?;
                let from = source.rate();
                let (tx, rx) = RingBuffer::new(from as usize / 4);
                let output = devices::open_output(&device, move |rate| {
                    let mut feed: LiveFeed = LiveFeed::new(rx, from, rate, 0.015);
                    move |out: &mut [f32]| {
                        feed.pull(out.len() / 2, |frame, [sample]| {
                            out[frame * 2] = sample;
                            out[frame * 2 + 1] = sample;
                        })
                    }
                })
                .ok()?;
                Some((output, tx))
            }
        };
        Some(Self {
            source,
            dry: Vec::with_capacity(MAX_BLOCK),
            cable,
            fresh: true,
        })
    }

    fn is_lost(&self) -> bool {
        matches!(&self.source, Source::Microphone(stream, _) if stream.is_lost())
            || self
                .cable
                .as_ref()
                .is_some_and(|(cable, _)| cable.is_lost())
    }

    fn poll(&mut self) -> Poll {
        if self.source.available() == 0 {
            return Poll::Wait(Duration::from_millis(1));
        }
        Poll::Ready {
            rate: self.source.rate(),
            fresh: std::mem::take(&mut self.fresh),
        }
    }

    fn read(&mut self, out: &mut [f32]) -> usize {
        let count = self.source.available().min(out.len());
        self.source.read(&mut out[..count]);
        self.dry.clear();
        self.dry.extend_from_slice(&out[..count]);
        count
    }

    fn write(&mut self, samples: &[f32], output: Output) {
        let Some((_, cable)) = &mut self.cable else {
            return;
        };
        let dry = match output {
            Output::Add(gain) => gain,
            Output::Replace => 0.0,
        };
        for (sample, voice) in samples.iter().zip(&self.dry) {
            let _ = cable.push(soft_clip(sample + voice * dry));
        }
    }
}

#[cfg(windows)]
mod direct {
    use super::*;
    use yapdeck_bus::{now_ms, Mode, Section, SLOTS};

    /// Longest silence between two blocks of a recording that is still going on.
    const STALL_MS: u64 = 120;
    /// How long the component may be silent before we listen without it. What comes in meanwhile is
    /// kept, so it has to fit into the ring of [`Source::microphone`].
    const PATIENCE_MS: u64 = 300;
    /// How often to look whether the component has started.
    const LOOK_MS: u64 = 100;

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Turn {
        Component,
        /// The microphone as we record it ourselves.
        Own,
        Nobody,
    }

    /// Decides whose audio is used. Both carry the same voice, so it is always just one of them.
    pub struct Turns {
        /// When the component delivered for the last time.
        heard: u64,
        pub last: Turn,
    }

    impl Turns {
        pub fn new(now: u64) -> Self {
            Self {
                heard: now,
                last: Turn::Nobody,
            }
        }

        /// Asked with whether each of them has audio ready.
        pub fn next(&mut self, now: u64, component: bool, own: bool) -> Turn {
            if component {
                self.heard = now;
                self.last = Turn::Component;
                return Turn::Component;
            }
            if own && now.saturating_sub(self.heard) >= PATIENCE_MS {
                self.last = Turn::Own;
                return Turn::Own;
            }
            Turn::Nobody
        }
    }

    /// The component inside the Windows audio engine, reached through shared memory.
    pub struct Direct {
        section: Option<Section>,
        looked: Option<u64>,
        /// The stream whose clock drives everything.
        leader: Option<(usize, u64)>,
        /// Keeps the microphone running when no other program is recording, and stands in for the
        /// component when that does not deliver.
        own: Option<Capture>,
        turns: Turns,
    }

    impl Direct {
        pub fn new(own: Option<Capture>) -> Self {
            Self {
                section: None,
                looked: None,
                leader: None,
                own,
                turns: Turns::new(now_ms()),
            }
        }

        pub fn is_lost(&self) -> bool {
            self.own.as_ref().is_some_and(Capture::is_lost)
        }

        pub fn pass(&mut self) {
            if let Some(section) = &self.section {
                for slot in &section.slots {
                    slot.set_mode(Mode::Pass, 1.0);
                }
            }
            self.leader = None;
        }

        /// Finds the stream to follow. Returns its rate, if it is not the one from before, and
        /// whether it has audio.
        fn follow(&mut self, now: u64) -> Option<(u32, bool, bool)> {
            if self.section.is_none() && self.looked.is_none_or(|at| now >= at + LOOK_MS) {
                self.looked = Some(now);
                self.section = Section::open();
            }
            let section = self.section.as_ref()?;
            section.app_heartbeat.store(now, Relaxed);
            let running = |index: usize| {
                let slot = &section.slots[index];
                slot.is_live(now) && now.saturating_sub(slot.heartbeat.load(Relaxed)) < STALL_MS
            };
            let kept = self.leader.filter(|(index, owner)| {
                running(*index) && section.slots[*index].owner.load(Relaxed) == *owner
            });
            let fresh = kept.is_none();
            if fresh {
                self.leader = (0..SLOTS)
                    .find(|index| running(*index))
                    .map(|index| (index, section.slots[index].owner.load(Relaxed)));
                if let Some((index, _)) = self.leader {
                    section.slots[index].mic.trim(0);
                }
            }
            let slot = &section.slots[self.leader?.0];
            let rate = slot.sample_rate.load(Relaxed).max(8000);
            Some((rate, fresh, slot.mic.available() > 0))
        }

        pub fn poll(&mut self) -> Poll {
            let now = now_ms();
            let found = self.follow(now);
            let before = self.turns.last;
            let ready = found.is_some_and(|(_, _, ready)| ready);
            let own = self.own.as_ref().is_some_and(|own| own.available() > 0);
            match (self.turns.next(now, ready, own), found, &mut self.own) {
                (Turn::Component, Some((rate, fresh, _)), own) => {
                    // The same audio, a moment later.
                    if let Some(own) = own {
                        own.discard();
                    }
                    Poll::Ready {
                        rate,
                        fresh: fresh && before != Turn::Own,
                    }
                }
                (Turn::Own, _, Some(own)) => own.poll(),
                (_, None, None) if self.section.is_none() => {
                    Poll::Wait(Duration::from_millis(LOOK_MS))
                }
                (_, None, None) => Poll::Wait(Duration::from_millis(30)),
                (_, None, Some(_)) if before != Turn::Own => Poll::Wait(Duration::from_millis(20)),
                _ => Poll::Wait(Duration::from_millis(1)),
            }
        }

        pub fn read(&mut self, out: &mut [f32]) -> usize {
            if let (Turn::Own, Some(own)) = (self.turns.last, &mut self.own) {
                return own.read(out);
            }
            let (Some(section), Some((index, _))) = (&self.section, self.leader) else {
                return 0;
            };
            let ring = &section.slots[index].mic;
            let count = ring.available().min(out.len());
            if count == 0 || !ring.pop(&mut out[..count]) {
                return 0;
            }
            count
        }

        /// Every stream of the same rate gets the same audio. Windows normally runs just one.
        pub fn write(&mut self, samples: &[f32], output: Output) {
            if self.turns.last == Turn::Own {
                return;
            }
            let (Some(section), Some((index, _))) = (&self.section, self.leader) else {
                return;
            };
            let rate = section.slots[index].sample_rate.load(Relaxed);
            let now = now_ms();
            for slot in section.slots.iter().filter(|slot| slot.is_live(now)) {
                if slot.sample_rate.load(Relaxed) != rate {
                    continue;
                }
                slot.mix.push(samples.iter().copied());
                match output {
                    Output::Add(gain) => slot.set_mode(Mode::Mix, gain),
                    Output::Replace => slot.set_mode(Mode::Replace, 1.0),
                }
            }
        }
    }

    impl Capture {
        fn available(&self) -> usize {
            self.source.available()
        }

        /// Empties a recording that is not needed, because the component delivers the same.
        fn discard(&mut self) {
            if let Source::Microphone(_, ring) = &mut self.source {
                if let Ok(chunk) = ring.read_chunk(ring.slots()) {
                    chunk.commit_all();
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn we_listen_ourselves_only_while_the_component_is_silent() {
            let mut turns = Turns::new(1000);
            assert_eq!(turns.next(1000, false, true), Turn::Nobody);
            assert_eq!(turns.next(1299, false, true), Turn::Nobody);
            assert_eq!(turns.next(1300, false, true), Turn::Own);
            assert_eq!(turns.next(1301, false, false), Turn::Nobody);
            assert_eq!(turns.next(1310, false, true), Turn::Own);
            // It starts to deliver, and a short gap in it is only waited for.
            assert_eq!(turns.next(1320, true, true), Turn::Component);
            assert_eq!(turns.next(1500, false, true), Turn::Nobody);
            assert_eq!(turns.last, Turn::Component);
            assert_eq!(turns.next(1510, true, true), Turn::Component);
            assert_eq!(turns.next(1810, false, true), Turn::Own);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_keep_one_rate_when_the_microphone_changes_its_own() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut recorder = Recorder::new(tx, 16_000);
        assert!(recorder.take(&[0.5; 1600]));
        recorder.set_rate(48_000);
        assert!(recorder.take(&[0.5; 4800]));
        let audio: Vec<f32> = rx.try_iter().flatten().collect();
        assert!((audio.len() as i32 - 9600).abs() < 8, "{}", audio.len());
        drop(rx);
        assert!(!recorder.take(&[0.0]));
    }
}
