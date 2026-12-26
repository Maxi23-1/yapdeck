//! Keeps every playing sound's rings full, on one thread that sleeps when nothing plays.

use crate::{
    decode::Decoder,
    mic::MicMessage,
    monitor::Monitor,
    outlet::{Voice, VoiceControl},
    Event, NowPlaying, Play, RATE,
};
use rtrb::{Producer, RingBuffer};
use std::{
    path::PathBuf,
    sync::{
        atomic::Ordering::*,
        mpsc::{Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Audio decoded ahead of time, per sound and outlet.
const AHEAD_SECONDS: f32 = 0.4;
const RING: usize = (RATE as f32 * AHEAD_SECONDS) as usize * 2;
/// Rings are topped up this often while something plays.
const TICK: Duration = Duration::from_millis(40);
/// A sound nobody has pulled for this long is over: there is no device to play it on.
const UNHEARD: Duration = Duration::from_millis(1500);

pub enum PlayerMessage {
    Play(u64, Play),
    Stop { id: u64, fade: f32 },
    StopSound { sound: String, fade: f32 },
    StopAll { fade: f32 },
    Pause(u64, bool),
    Loop(u64, bool),
    Seek(u64, f32),
    SoundGain { sound: String, gain: f32 },
    Volumes(Volumes),
    Output(Option<String>),
    OwnVoice(Option<rtrb::Consumer<f32>>, u32),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    /// Sounds in your headphones.
    pub monitor: f32,
    /// Sounds in the microphone.
    pub mic: f32,
}

/// One copy of a sound on its way to one outlet.
struct Feed {
    ring: Producer<f32>,
    control: Arc<VoiceControl>,
}

struct Playing {
    id: u64,
    sound: String,
    path: PathBuf,
    gain: f32,
    duration: f32,
    looping: bool,
    paused: bool,
    to_monitor: bool,
    to_mic: bool,
    decoder: Option<Decoder>,
    pending: Vec<f32>,
    monitor: Option<Feed>,
    mic: Option<Feed>,
    /// Where in the file the current feeds started.
    origin: f32,
    last_heard: (u64, Instant),
}

pub struct Player {
    pub inbox: Receiver<PlayerMessage>,
    pub mic: Sender<MicMessage>,
    pub monitor: Monitor,
    pub volumes: Volumes,
    pub now: Arc<Mutex<Vec<NowPlaying>>>,
    pub events: Box<dyn Fn(Event) + Send>,
}

impl Player {
    pub fn run(mut self) {
        yapdeck_dsp::prepare_thread();
        let mut playing: Vec<Playing> = Vec::new();
        loop {
            let wait = if !playing.is_empty() {
                TICK
            } else if self.monitor.is_open() {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(3600)
            };
            let first = match self.inbox.recv_timeout(wait) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            for message in first
                .into_iter()
                .chain(self.inbox.try_iter().collect::<Vec<_>>())
            {
                if matches!(message, PlayerMessage::Quit) {
                    return;
                }
                self.receive(message, &mut playing);
            }
            playing.retain_mut(|sound| {
                let alive = sound.feed();
                if !alive {
                    (self.events)(Event::Ended {
                        id: sound.id,
                        sound: sound.sound.clone(),
                    });
                }
                alive
            });
            if !self.monitor.tend(!playing.is_empty()) {
                // The headphones went away. Carry on through whatever the system uses now.
                for sound in &mut playing {
                    if sound.monitor.take().is_some() {
                        let at = sound.position();
                        self.start(sound, at);
                    }
                }
            }
            self.publish(&playing);
        }
    }

    fn receive(&mut self, message: PlayerMessage, playing: &mut Vec<Playing>) {
        match message {
            PlayerMessage::Play(id, play) => match Decoder::open(&play.path) {
                Ok(decoder) => {
                    let duration = decoder.duration().or(play.duration).unwrap_or(0.0);
                    let mut sound = Playing {
                        id,
                        sound: play.sound,
                        path: play.path,
                        gain: play.gain,
                        duration,
                        looping: play.looping,
                        paused: false,
                        to_monitor: play.to_monitor,
                        to_mic: play.to_mic,
                        decoder: Some(decoder),
                        pending: Vec::new(),
                        monitor: None,
                        mic: None,
                        origin: 0.0,
                        last_heard: (0, Instant::now()),
                    };
                    self.start(&mut sound, play.start);
                    (self.events)(Event::Started {
                        id,
                        sound: sound.sound.clone(),
                    });
                    playing.push(sound);
                }
                Err(error) => (self.events)(Event::Failed {
                    sound: play.sound,
                    reason: error.to_string(),
                }),
            },
            PlayerMessage::Stop { id, fade } => playing
                .iter_mut()
                .filter(|p| p.id == id)
                .for_each(|p| p.stop(fade)),
            PlayerMessage::StopSound { sound, fade } => playing
                .iter_mut()
                .filter(|p| p.sound == sound)
                .for_each(|p| p.stop(fade)),
            PlayerMessage::StopAll { fade } => playing.iter_mut().for_each(|p| p.stop(fade)),
            PlayerMessage::Pause(id, paused) => {
                for sound in playing.iter_mut().filter(|p| p.id == id) {
                    sound.paused = paused;
                    sound.last_heard.1 = Instant::now();
                    sound
                        .feeds()
                        .for_each(|feed| feed.control.paused.store(paused, Relaxed));
                }
            }
            PlayerMessage::Loop(id, looping) => playing
                .iter_mut()
                .filter(|p| p.id == id)
                .for_each(|p| p.looping = looping),
            PlayerMessage::Seek(id, seconds) => {
                for sound in playing.iter_mut().filter(|p| p.id == id) {
                    sound.feeds().for_each(|feed| feed.control.stop(0.02));
                    self.start(sound, seconds);
                }
            }
            PlayerMessage::SoundGain { sound, gain } => {
                for playing in playing.iter_mut().filter(|p| p.sound == sound) {
                    playing.gain = gain;
                    playing.apply(self.volumes);
                }
            }
            PlayerMessage::Volumes(volumes) => {
                self.volumes = volumes;
                playing.iter_mut().for_each(|p| p.apply(volumes));
            }
            PlayerMessage::Output(device) => {
                self.monitor.set_device(device);
                for sound in playing.iter_mut() {
                    if sound.monitor.take().is_some() {
                        let at = sound.position();
                        self.start(sound, at);
                    }
                }
            }
            PlayerMessage::OwnVoice(ring, rate) => self.monitor.hear_own_voice(ring, rate),
            PlayerMessage::Quit => {}
        }
    }

    /// Points a sound at `seconds` and hooks fresh rings up to its outlets.
    fn start(&mut self, sound: &mut Playing, seconds: f32) {
        if sound.decoder.is_none() {
            sound.decoder = Decoder::open(&sound.path).ok();
        }
        if let Some(decoder) = &mut sound.decoder {
            // The decoder may already be past this point, so even zero needs a seek.
            if seconds > 0.0 || sound.origin > 0.0 || sound.monitor.is_some() || sound.mic.is_some()
            {
                let _ = decoder.seek(seconds);
            }
        }
        sound.pending.clear();
        sound.origin = seconds;
        sound.last_heard = (0, Instant::now());

        let (monitor, monitor_voice) = feed(sound.gain * self.volumes.monitor, sound.to_monitor);
        let (mic, mic_voice) = feed(sound.gain * self.volumes.mic, sound.to_mic);
        (sound.monitor, sound.mic) = (monitor, mic);
        if sound.paused {
            sound
                .feeds()
                .for_each(|feed| feed.control.paused.store(true, Relaxed));
        }
        // Filled before the outlets see it, so the first block is never short.
        sound.feed();
        if let Some(voice) = monitor_voice {
            if !self.monitor.play(voice) {
                sound.monitor = None;
            }
        }
        if let Some(voice) = mic_voice {
            let _ = self.mic.send(MicMessage::Play(voice));
        }
    }

    fn publish(&self, playing: &[Playing]) {
        let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
        now.clear();
        now.extend(playing.iter().map(|sound| NowPlaying {
            id: sound.id,
            sound: sound.sound.clone(),
            position: sound.position(),
            duration: sound.duration,
            paused: sound.paused,
            looping: sound.looping,
        }));
    }
}

fn feed(gain: f32, wanted: bool) -> (Option<Feed>, Option<Voice>) {
    if !wanted {
        return (None, None);
    }
    let (ring, rx) = RingBuffer::new(RING);
    let control = VoiceControl::new(gain);
    let voice = Voice::new(rx, control.clone());
    (Some(Feed { ring, control }), Some(voice))
}

impl Playing {
    fn feeds(&mut self) -> impl Iterator<Item = &mut Feed> {
        self.monitor.iter_mut().chain(self.mic.iter_mut())
    }

    fn frames_played(&self) -> u64 {
        let played = |feed: &Option<Feed>| {
            feed.as_ref()
                .map_or(0, |feed| feed.control.frames_played.load(Relaxed))
        };
        played(&self.monitor).max(played(&self.mic))
    }

    fn position(&self) -> f32 {
        let at = self.origin + self.frames_played() as f32 / RATE as f32;
        if self.looping && self.duration > 0.0 {
            at % self.duration
        } else if self.duration > 0.0 {
            at.min(self.duration)
        } else {
            at
        }
    }

    fn stop(&mut self, fade: f32) {
        self.decoder = None;
        self.looping = false;
        self.paused = false;
        self.feeds().for_each(|feed| feed.control.stop(fade));
    }

    fn apply(&mut self, volumes: Volumes) {
        let gain = self.gain;
        if let Some(feed) = &self.monitor {
            feed.control.gain.set(gain * volumes.monitor);
        }
        if let Some(feed) = &self.mic {
            feed.control.gain.set(gain * volumes.mic);
        }
    }

    /// Tops up the rings. Returns false once the sound is over everywhere.
    fn feed(&mut self) -> bool {
        while self.pending.is_empty() || self.deliver() {
            let Some(decoder) = &mut self.decoder else {
                break;
            };
            match decoder.next(&mut self.pending) {
                Ok(true) => {}
                _ if self.looping && decoder.seek(0.0).is_ok() => {
                    if self.duration <= 0.0 {
                        break;
                    }
                }
                _ => {
                    self.decoder = None;
                    break;
                }
            }
        }
        if self.decoder.is_none() && self.pending.is_empty() {
            self.feeds()
                .for_each(|feed| feed.control.complete.store(true, Release));
        }

        let played = self.frames_played();
        if played != self.last_heard.0 || self.paused {
            self.last_heard = (played, Instant::now());
        }
        let finished = |feed: &Option<Feed>| {
            feed.as_ref()
                .is_none_or(|f| f.control.finished.load(Acquire))
        };
        let over = finished(&self.monitor) && finished(&self.mic);
        // The microphone copy has nobody to pull it unless some program is recording.
        let monitor_done = self.monitor.is_some() && finished(&self.monitor);
        !(over
            || (monitor_done && self.decoder.is_none() && self.mic_is_unheard())
            || self.last_heard.1.elapsed() > UNHEARD)
    }

    fn mic_is_unheard(&self) -> bool {
        self.mic
            .as_ref()
            .is_some_and(|feed| feed.control.frames_played.load(Relaxed) == 0)
    }

    /// Moves pending audio into the rings. True when all of it fitted.
    ///
    /// Both rings advance together. One that nobody pulls must not hold back the other, so its
    /// share is dropped once it is full and the other has room.
    fn deliver(&mut self) -> bool {
        let room = |feed: &Option<Feed>| feed.as_ref().map_or(0, |feed| feed.ring.slots());
        let count = room(&self.monitor)
            .max(room(&self.mic))
            .min(self.pending.len())
            & !1;
        for feed in self.monitor.iter_mut().chain(self.mic.iter_mut()) {
            let count = count.min(feed.ring.slots()) & !1;
            if let Ok(chunk) = feed.ring.write_chunk_uninit(count) {
                chunk.fill_from_iter(self.pending[..count].iter().copied());
            }
        }
        self.pending.drain(..count);
        self.pending.is_empty()
    }
}
