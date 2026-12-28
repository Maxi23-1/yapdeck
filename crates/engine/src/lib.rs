//! Playback, mixing, devices and the live voice chain. See `docs/ARCHITECTURE.md`.
//!
//! [`Engine`] is a handle to two threads: one that decodes and feeds sounds, and one that follows
//! the microphone. Both sleep when there is nothing to do.

mod decode;
mod devices;
mod feed;
mod limiter;
mod live;
mod mic;
mod monitor;
mod noise;
mod outlet;
mod player;
mod priority;
mod resample;
mod strong;

pub use decode::{analyse, bars, decode_all, write_wav, Analysis, Decoder};
pub use devices::{list as list_devices, raw_id, DeviceInfo, DeviceList, Direction};
pub use feed::Feed;
pub use live::LiveOutput;
pub use noise::{NoiseFilter, NoiseMode, NoiseSettings};
pub use player::Stream;
pub use priority::{lower as work_quietly, raise as work_in_time};
pub use strong::{check_strong_filter, set_strong_filter};

use limiter::Limiter;
use mic::{MicMessage, MicSettings, MicThread};
use monitor::Monitor;
use outlet::AtomicF32;
use player::{Player, PlayerMessage, Volumes};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::*},
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
};
use yapdeck_dsp::EffectConfig;

/// Everything inside the engine runs at this rate.
pub const RATE: u32 = 48_000;

/// How sounds and effects reach other programs.
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    /// Into the real microphone. Windows only.
    Direct,
    /// Through a virtual cable: the id of its output side.
    Virtual(String),
    /// Nowhere. Sounds only play in your headphones.
    Off,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub output: Option<String>,
    pub input: Option<String>,
    pub route: Route,
    pub monitor_volume: f32,
    pub mic_volume: f32,
    pub voice_volume: f32,
    pub mute_voice_while_playing: bool,
    /// Level sounds drop to while you talk. 1.0 leaves them alone.
    pub duck: f32,
    pub noise: NoiseSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output: None,
            input: None,
            route: Route::Off,
            monitor_volume: 1.0,
            mic_volume: 1.0,
            voice_volume: 1.0,
            mute_voice_while_playing: false,
            duck: 1.0,
            noise: NoiseSettings::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Play {
    /// Library id, or any name for a one-off preview.
    pub sound: String,
    pub path: PathBuf,
    pub gain: f32,
    pub start: f32,
    pub looping: bool,
    pub to_monitor: bool,
    pub to_mic: bool,
    /// Used when the file does not say how long it is.
    pub duration: Option<f32>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    Started {
        id: u64,
        sound: String,
    },
    Ended {
        id: u64,
        sound: String,
    },
    Failed {
        sound: String,
        reason: String,
    },
    /// A sound is `left` seconds from its end. See [`Engine::cue`].
    Cue {
        id: u64,
        left: f32,
    },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub id: u64,
    pub sound: String,
    pub position: f32,
    pub duration: f32,
    pub paused: bool,
    pub looping: bool,
}

/// Peaks since the last reading, written by the audio threads.
#[derive(Default)]
pub(crate) struct Meters {
    mic: AtomicF32,
    voice: AtomicF32,
    sounds: AtomicF32,
    monitor: AtomicF32,
    effect_delay: AtomicF32,
    capturing: AtomicBool,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Levels {
    pub mic: f32,
    pub voice: f32,
    pub sounds: f32,
    pub monitor: f32,
    /// Seconds that effects and noise suppression add to your voice.
    pub effect_delay: f32,
    /// Microphone audio is flowing right now.
    pub capturing: bool,
}

pub struct Engine {
    player: Sender<PlayerMessage>,
    mic: Sender<MicMessage>,
    settings: Mutex<Settings>,
    now: Arc<Mutex<Vec<NowPlaying>>>,
    meters: Arc<Meters>,
    next_id: AtomicU64,
    threads: Vec<JoinHandle<()>>,
}

impl Engine {
    pub fn new(settings: Settings, events: impl Fn(Event) + Send + 'static) -> Self {
        let meters = Arc::new(Meters::default());
        let now = Arc::new(Mutex::new(Vec::new()));
        let (player_tx, player_rx) = channel();
        let (mic_tx, mic_rx) = channel();

        let to_player = player_tx.clone();
        let mic = MicThread {
            inbox: mic_rx,
            meters: meters.clone(),
            own_voice: Box::new(move |ring, rate| {
                let _ = to_player.send(PlayerMessage::OwnVoice(ring, rate));
            }),
            settings: mic_settings(&settings),
        };
        let mut monitor = Monitor::new(meters.clone());
        monitor.set_device(settings.output.clone());
        let player = Player {
            inbox: player_rx,
            mic: mic_tx.clone(),
            monitor,
            volumes: volumes(&settings),
            now: now.clone(),
            events: Box::new(events),
            cushion: 0.0,
        };
        let spawn = |name: &str, work: Box<dyn FnOnce() + Send>| {
            thread::Builder::new()
                .name(name.into())
                .spawn(work)
                .expect("the system can start a thread")
        };
        let threads = vec![
            spawn("player", Box::new(move || player.run())),
            spawn("microphone", Box::new(move || mic.run())),
        ];
        Self {
            player: player_tx,
            mic: mic_tx,
            settings: Mutex::new(settings),
            now,
            meters,
            next_id: AtomicU64::new(1),
            threads,
        }
    }

    pub fn apply(&self, settings: Settings) {
        let mut current = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        if current.output != settings.output {
            self.tell_player(PlayerMessage::Output(settings.output.clone()));
        }
        if volumes(&current) != volumes(&settings) {
            self.tell_player(PlayerMessage::Volumes(volumes(&settings)));
        }
        if mic_settings(&current) != mic_settings(&settings) {
            self.tell_mic(MicMessage::Settings(mic_settings(&settings)));
        }
        if current.noise.mode != settings.noise.mode {
            if let Some(mode) = settings.noise.mode {
                self.load_noise_filter(mode);
            }
        }
        *current = settings;
    }

    /// Tries once more to load the chosen noise filter, after its library arrived.
    pub fn reload_noise_filter(&self) {
        let mode = self
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .noise
            .mode;
        if let Some(mode) = mode {
            self.load_noise_filter(mode);
        }
    }

    /// Your voice stays as it is until the filter is ready.
    fn load_noise_filter(&self, mode: NoiseMode) {
        let mic = self.mic.clone();
        let load = move || {
            // Without the library of the strong filter the voice goes on as it is.
            if let Ok(filter) = NoiseFilter::new(mode) {
                let _ = mic.send(MicMessage::Noise(Box::new(filter)));
            }
        };
        let thread = thread::Builder::new().name("noise filter".into());
        thread.spawn(load).expect("the system can start a thread");
    }

    pub fn play(&self, play: Play) -> u64 {
        self.fade_in(play, 0.0)
    }

    /// The same, rising from silence over some seconds.
    pub fn fade_in(&self, play: Play, seconds: f32) -> u64 {
        let id = self.next_id.fetch_add(1, Relaxed);
        self.tell_player(PlayerMessage::Play(id, play, seconds));
        id
    }

    /// Ends a sound with a fade as long as you like. [`Self::stop`] is for short ones.
    pub fn fade_out(&self, id: u64, seconds: f32) {
        self.tell_player(PlayerMessage::FadeOut(id, seconds));
    }

    /// Asks for an [`Event::Cue`] this many seconds before the end of a sound. It is sent once, at
    /// the right moment even after pausing or seeking. `None` takes the request back.
    pub fn cue(&self, id: u64, before_end: Option<f32>) {
        self.tell_player(PlayerMessage::Cue(id, before_end));
    }

    /// Plays something that is made on the way. The file in `play` is not looked at.
    pub fn play_stream(&self, play: Play, stream: Box<dyn Stream>) -> u64 {
        let id = self.next_id.fetch_add(1, Relaxed);
        self.tell_player(PlayerMessage::PlayStream(id, play, stream));
        id
    }

    /// A way into your headphones for sound that is made live. See [`Feed`].
    pub fn feed(&self) -> Feed {
        let feed = Feed::new();
        self.tell_player(PlayerMessage::Feed(feed.0.clone()));
        feed
    }

    pub fn stop(&self, id: u64, fade: f32) {
        self.tell_player(PlayerMessage::Stop { id, fade });
    }

    pub fn stop_sound(&self, sound: &str, fade: f32) {
        let sound = sound.to_owned();
        self.tell_player(PlayerMessage::StopSound { sound, fade });
    }

    pub fn stop_all(&self, fade: f32) {
        self.tell_player(PlayerMessage::StopAll { fade });
    }

    pub fn pause(&self, id: u64, paused: bool) {
        self.tell_player(PlayerMessage::Pause(id, paused));
    }

    pub fn set_loop(&self, id: u64, looping: bool) {
        self.tell_player(PlayerMessage::Loop(id, looping));
    }

    pub fn seek(&self, id: u64, seconds: f32) {
        self.tell_player(PlayerMessage::Seek(id, seconds));
    }

    /// Changes the level of a sound that may be playing.
    pub fn set_sound_gain(&self, sound: &str, gain: f32) {
        let sound = sound.to_owned();
        self.tell_player(PlayerMessage::SoundGain { sound, gain });
    }

    pub fn now_playing(&self) -> Vec<NowPlaying> {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Turns voice effects on, or off with `None`.
    pub fn set_voice(&self, effects: Option<Vec<EffectConfig>>) {
        self.tell_mic(MicMessage::SetVoice(effects));
    }

    pub fn set_voice_param(&self, effect: usize, param: &str, value: f32) {
        self.tell_mic(MicMessage::SetParam(effect, param.to_owned(), value));
    }

    pub fn set_effect_enabled(&self, effect: usize, on: bool) {
        self.tell_mic(MicMessage::SetEffectEnabled(effect, on));
    }

    pub fn hear_self(&self, on: bool) {
        self.tell_mic(MicMessage::HearSelf(on));
    }

    /// Keeps the microphone open so [`Self::levels`] shows it even if nothing else records.
    pub fn watch_mic(&self, on: bool) {
        self.tell_mic(MicMessage::Watch(on));
    }

    /// Collects your voice, after effects, until the receiver is dropped or recording stops. Mono at
    /// [`RATE`].
    pub fn record_voice(&self) -> Receiver<Vec<f32>> {
        let (tx, rx) = channel();
        self.tell_mic(MicMessage::Record(Some(tx)));
        rx
    }

    pub fn stop_recording(&self) {
        self.tell_mic(MicMessage::Record(None));
    }

    /// Sends a program's audio to others along with your voice, until the result is dropped.
    /// Returns where to write it: mono at [`RATE`]. Whoever writes may be late by up to `delay`
    /// seconds without anybody hearing it, and that is how much later it is heard.
    pub fn share(&self, gain: f32, delay: f32) -> (rtrb::Producer<f32>, Share) {
        // Half a second, which is only ever used while nothing records.
        let (tx, rx) = rtrb::RingBuffer::new(RATE as usize / 2);
        let id = self.next_id.fetch_add(1, Relaxed);
        let gain = Arc::new(AtomicF32::new(gain));
        self.tell_mic(MicMessage::Share(id, rx, gain.clone(), delay));
        let mic = self.mic.clone();
        (tx, Share { id, gain, mic })
    }

    /// Reads the meters and starts a new measurement.
    pub fn levels(&self) -> Levels {
        Levels {
            mic: self.meters.mic.take(),
            voice: self.meters.voice.take(),
            sounds: self.meters.sounds.take(),
            monitor: self.meters.monitor.take(),
            effect_delay: self.meters.effect_delay.get(),
            capturing: self.meters.capturing.load(Relaxed),
        }
    }

    // A send fails only while the engine shuts down.
    fn tell_player(&self, message: PlayerMessage) {
        let _ = self.player.send(message);
    }

    fn tell_mic(&self, message: MicMessage) {
        let _ = self.mic.send(message);
    }
}

/// A program that others hear. See [`Engine::share`].
pub struct Share {
    id: u64,
    gain: Arc<AtomicF32>,
    mic: Sender<MicMessage>,
}

impl Share {
    pub fn set_gain(&self, gain: f32) {
        self.gain.set(gain);
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        let _ = self.mic.send(MicMessage::Unshare(self.id));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.tell_player(PlayerMessage::Quit);
        self.tell_mic(MicMessage::Quit);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn volumes(settings: &Settings) -> Volumes {
    Volumes {
        monitor: settings.monitor_volume,
        mic: settings.mic_volume,
    }
}

fn mic_settings(settings: &Settings) -> MicSettings {
    MicSettings {
        input: settings.input.clone(),
        route: settings.route.clone(),
        voice_gain: settings.voice_volume,
        mute_while_playing: settings.mute_voice_while_playing,
        duck: settings.duck,
        noise: settings.noise,
    }
}

/// Transparent up to 0.8, then bends towards 1.0 instead of clipping.
fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let size = x.abs();
    if size <= KNEE {
        return x;
    }
    let over = (size - KNEE) / (1.0 - KNEE);
    (KNEE + (1.0 - KNEE) * (over / (1.0 + over))).copysign(x)
}
