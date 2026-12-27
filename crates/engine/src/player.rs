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
/// Rings are topped up this often while something plays.
const TICK: Duration = Duration::from_millis(40);
/// A sound nobody has pulled for this long is over: there is no device to play it on.
const UNHEARD: Duration = Duration::from_millis(1500);

/// Where a playing sound comes from: a file, or something that is made while it plays.
pub trait Stream: Send {
    /// Appends the next stretch of interleaved stereo at [`RATE`]. False at the end.
    fn next(&mut self, out: &mut Vec<f32>) -> bool;
    /// False if it cannot go there.
    fn seek(&mut self, seconds: f32) -> bool;
    /// Seconds that are made ahead of time. Changes are heard this much later.
    fn ahead(&self) -> f32 {
        AHEAD_SECONDS
    }
    /// The moment that is heard after `seconds`, for streams that go around in circles.
    fn moment(&self, seconds: f32) -> f32 {
        seconds
    }
}

impl Stream for Decoder {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        matches!(Decoder::next(self, out), Ok(true))
    }

    fn seek(&mut self, seconds: f32) -> bool {
        Decoder::seek(self, seconds).is_ok()
    }
}

/// How long before a cue this thread stops waiting for its regular turn.
const CLOSE: Duration = Duration::from_millis(5);

/// Seconds left of a sound once it has reached its cue, which is `before` seconds from the end.
fn due(position: f32, duration: f32, before: f32) -> Option<f32> {
    let left = (duration - position).max(0.0);
    (duration > 0.0 && left <= before + CLOSE.as_secs_f32()).then_some(left)
}

pub enum PlayerMessage {
    /// The number is a fade at the start, in seconds.
    Play(u64, Play, f32),
    /// Instead of the file named in it.
    PlayStream(u64, Play, Box<dyn Stream>),
    Stop {
        id: u64,
        fade: f32,
    },
    StopSound {
        sound: String,
        fade: f32,
    },
    StopAll {
        fade: f32,
    },
    Pause(u64, bool),
    Loop(u64, bool),
    /// Ends a sound with a long fade, which goes on while the next one plays.
    FadeOut(u64, f32),
    /// Asks for an [`Event::Cue`] this many seconds before the end, or no longer.
    Cue(u64, Option<f32>),
    Seek(u64, f32),
    SoundGain {
        sound: String,
        gain: f32,
    },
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
    /// Gone as soon as the sound is stopped, so that its file can be deleted.
    stream: Option<Box<dyn Stream>>,
    /// The stream has nothing more to give.
    over: bool,
    pending: Vec<f32>,
    monitor: Option<Feed>,
    mic: Option<Feed>,
    /// Where in the file the current feeds started.
    origin: f32,
    last_heard: (u64, Instant),
    /// For the next start only.
    fade_in: f32,
    /// Fades out for good.
    leaving: bool,
    cue: Option<f32>,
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
                let cues = playing.iter().filter_map(Playing::until_cue);
                cues.min().map_or(TICK, |cue| cue.clamp(CLOSE, TICK))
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
                if let Some(left) = sound.take_cue().filter(|_| alive) {
                    (self.events)(Event::Cue { id: sound.id, left });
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
            PlayerMessage::Play(id, play, fade) => match Decoder::open(&play.path) {
                Ok(decoder) => {
                    let duration = decoder.duration().or(play.duration).unwrap_or(0.0);
                    playing.push(self.begin(id, play, duration, Box::new(decoder), fade));
                }
                Err(error) => (self.events)(Event::Failed {
                    sound: play.sound,
                    reason: error.to_string(),
                }),
            },
            PlayerMessage::PlayStream(id, play, stream) => {
                let duration = play.duration.unwrap_or(0.0);
                playing.push(self.begin(id, play, duration, stream, 0.0));
            }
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
            PlayerMessage::FadeOut(id, seconds) => {
                for sound in playing.iter_mut().filter(|p| p.id == id) {
                    sound.leaving = true;
                    sound.looping = false;
                    sound.feeds().for_each(|feed| feed.control.fall(seconds));
                }
            }
            PlayerMessage::Cue(id, before) => playing
                .iter_mut()
                .filter(|p| p.id == id)
                .for_each(|p| p.cue = before),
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

    fn begin(
        &mut self,
        id: u64,
        play: Play,
        duration: f32,
        stream: Box<dyn Stream>,
        fade_in: f32,
    ) -> Playing {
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
            stream: Some(stream),
            over: false,
            pending: Vec::new(),
            monitor: None,
            mic: None,
            origin: 0.0,
            last_heard: (0, Instant::now()),
            fade_in,
            leaving: false,
            cue: None,
        };
        self.start(&mut sound, play.start);
        (self.events)(Event::Started {
            id,
            sound: sound.sound.clone(),
        });
        sound
    }

    /// Points a sound at `seconds` and hooks fresh rings up to its outlets.
    fn start(&mut self, sound: &mut Playing, seconds: f32) {
        if sound.leaving {
            // Its place is taken already.
            return sound.stop(0.0);
        }
        if sound.stream.is_none() {
            let decoder = Decoder::open(&sound.path).ok();
            sound.stream = decoder.map(|decoder| Box::new(decoder) as Box<dyn Stream>);
        }
        if let Some(stream) = &mut sound.stream {
            // It may already be past this point, so even zero needs a seek.
            if seconds > 0.0 || sound.origin > 0.0 || sound.monitor.is_some() || sound.mic.is_some()
            {
                stream.seek(seconds);
            }
        }
        sound.over = sound.stream.is_none();
        sound.pending.clear();
        sound.origin = seconds;
        sound.last_heard = (0, Instant::now());

        let ahead = sound.stream.as_ref().map_or(AHEAD_SECONDS, |s| s.ahead());
        let fade_in = std::mem::take(&mut sound.fade_in);
        let gains = [self.volumes.monitor, self.volumes.mic].map(|volume| sound.gain * volume);
        let (monitor, monitor_voice) = feed(gains[0], sound.to_monitor, ahead, fade_in);
        let (mic, mic_voice) = feed(gains[1], sound.to_mic, ahead, fade_in);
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

fn feed(gain: f32, wanted: bool, ahead: f32, fade_in: f32) -> (Option<Feed>, Option<Voice>) {
    if !wanted {
        return (None, None);
    }
    let (ring, rx) = RingBuffer::new((RATE as f32 * ahead) as usize * 2);
    let control = VoiceControl::new(gain);
    control.rise(fade_in);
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
        let at = self.stream.as_ref().map_or(at, |stream| stream.moment(at));
        if self.looping && self.duration > 0.0 {
            at % self.duration
        } else if self.duration > 0.0 {
            at.min(self.duration)
        } else {
            at
        }
    }

    /// How long until the cue, if this sound has one and gets there.
    fn until_cue(&self) -> Option<Duration> {
        let before = self.cue.filter(|_| !self.paused && !self.looping)?;
        let left = self.duration - before - self.position();
        Some(Duration::from_secs_f32(left.max(0.0)))
    }

    /// Seconds left of the sound, once, when it reaches its cue.
    fn take_cue(&mut self) -> Option<f32> {
        let before = self.cue.filter(|_| !self.paused && !self.looping)?;
        let left = due(self.position(), self.duration, before)?;
        self.cue = None;
        Some(left)
    }

    fn stop(&mut self, fade: f32) {
        self.cue = None;
        self.stream = None;
        self.over = true;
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
        let faded = |feed: &mut Feed| feed.control.finished.load(Acquire);
        if self.leaving && self.feeds().any(faded) {
            self.stop(0.02);
        }
        while !self.over && (self.pending.is_empty() || self.deliver()) {
            let Some(stream) = &mut self.stream else {
                break;
            };
            if stream.next(&mut self.pending) {
                continue;
            }
            // One without a length would start over forever.
            self.over = !(self.looping && self.duration > 0.0 && stream.seek(0.0));
        }
        if self.over && (self.pending.is_empty() || self.deliver()) {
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
            || (monitor_done && self.over && self.mic_is_unheard())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cue_is_due_near_its_moment_and_after_it() {
        assert_eq!(due(6.9, 10.0, 3.0), None);
        assert!(due(6.996, 10.0, 3.0).is_some());
        // Jumped to, or asked for too late: less is left than was asked for.
        assert_eq!(due(9.0, 10.0, 3.0), Some(1.0));
        assert_eq!(due(11.0, 10.0, 3.0), Some(0.0));
        // Nobody knows how long it is.
        assert_eq!(due(1.0, 0.0, 3.0), None);
    }
}
