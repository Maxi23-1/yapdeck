//! Plays a project, or runs through it faster than real time to export it.
//!
//! Every clip, track and the whole mix can have effects, and effects lag behind their input. Each
//! stage therefore reads ahead by its own lag, so everything stays in time.

use crate::{
    frames,
    media::{Pcm, Store},
    tone::Tone,
    Clip, Frame, Project, Track, RATE,
};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering::*},
        mpsc::{channel, Sender},
        Arc, Mutex, PoisonError,
    },
    thread,
};
use yapdeck_dsp::{tail_seconds, Chain, EffectConfig};
use yapdeck_engine::Stream;

const BLOCK: usize = 512;
/// Blends the old arrangement into the new one when something is moved while it plays.
const BLEND: usize = 720;
/// Takes the click out of a cut.
const EDGE: f32 = 96.0;
/// Changes are heard this much later.
const AHEAD: f32 = 0.15;
/// Seconds of recordings that are fetched from the disk before they are needed.
const FETCHED: f64 = 4.0;
/// Longest echo or reverb after the end.
const LONGEST_TAIL: f64 = 12.0;
const SILENCE: f32 = 4e-4;

/// The project as it is right now, shared between the window and whoever plays it.
pub struct Live {
    project: Mutex<Arc<Project>>,
    changes: AtomicU64,
    /// Recordings that can be played since.
    arrivals: AtomicU64,
    pub store: Arc<Store>,
}

impl Live {
    pub fn new(project: Project, store: impl Into<Arc<Store>>) -> Self {
        Self {
            project: Mutex::new(Arc::new(project)),
            changes: AtomicU64::new(1),
            arrivals: AtomicU64::new(1),
            store: store.into(),
        }
    }

    pub fn project(&self) -> Arc<Project> {
        let project = self.project.lock();
        project.unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set(&self, project: Project) {
        *self.project.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(project);
        self.changes.fetch_add(1, Release);
    }

    /// Call when a recording begins to be decoded, or when one at another speed has been made.
    pub fn arrived(&self) {
        self.arrivals.fetch_add(1, Release);
    }
}

/// A stretch to play, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub from: f64,
    pub to: f64,
    pub looped: bool,
}

pub struct Mixer {
    live: Arc<Live>,
    seen: (u64, u64),
    region: Option<Region>,
    graph: Graph,
    /// The arrangement before the last change, on its way out.
    leaving: Option<(Graph, usize)>,
    guard: Guard,
    /// Frames of near silence so far, after the last clip.
    quiet: i64,
    /// Fades in after a start in the middle of something.
    opening: f32,
    block: Vec<Frame>,
    old: Vec<Frame>,
    scout: Option<Scout>,
}

impl Mixer {
    /// Without a region it plays to the end, and then until echoes have died away.
    pub fn new(live: Arc<Live>, from: f64, region: Option<Region>) -> Self {
        let region = region.filter(|region| region.to - region.from > 0.01);
        let seen = (live.changes.load(Acquire), live.arrivals.load(Acquire));
        Self {
            graph: Graph::new(live.project(), &live.store, frames(from)),
            live,
            seen,
            region,
            leaving: None,
            guard: Guard::default(),
            quiet: 0,
            opening: if from > 0.0 { 0.0 } else { 1.0 },
            block: vec![[0.0; 2]; BLOCK],
            old: vec![[0.0; 2]; BLOCK],
            scout: None,
        }
    }

    /// Sends the scout ahead of what is mixed.
    fn look_ahead(&mut self) {
        let scout = self.scout.get_or_insert_with(Scout::new);
        let at = self.graph.at;
        if self.graph.fetched > at + frames(FETCHED / 2.0) {
            return;
        }
        let from = self.graph.fetched.max(at);
        let to = at + frames(FETCHED);
        self.graph.fetched = to;
        let mut stretches = vec![(from, to)];
        if let Some(region) = self.region.filter(|region| region.looped) {
            if to > frames(region.to) {
                let start = frames(region.from);
                stretches.push((start, start + frames(FETCHED / 2.0)));
            }
        }
        for (from, to) in stretches {
            scout.fetch(&self.graph.project, &self.live.store, from, to);
        }
    }

    /// Adopts what was changed in the window since the last block.
    fn follow(&mut self) {
        let now = (
            self.live.changes.load(Acquire),
            self.live.arrivals.load(Acquire),
        );
        if now == self.seen {
            return;
        }
        let project = self.live.project();
        let arrived = now.1 != self.seen.1;
        self.seen = now;
        if !arrived && self.graph.adopt(&project) {
            return;
        }
        let fresh = Graph::new(project, &self.live.store, self.graph.at);
        let old = std::mem::replace(&mut self.graph, fresh);
        self.leaving = Some((old, 0));
    }

    fn go_to(&mut self, at: i64) {
        self.graph = Graph::new(self.live.project(), &self.live.store, at);
        self.leaving = None;
        self.quiet = 0;
    }

    /// Frames until something has to happen, or `None` at the end.
    fn room(&mut self) -> Option<usize> {
        let at = self.graph.at;
        if let Some(region) = self.region {
            let left = frames(region.to) - at;
            if left > 0 {
                return Some((left as usize).min(BLOCK));
            }
            if !region.looped {
                return None;
            }
            self.go_to(frames(region.from));
            return Some(BLOCK.min(frames(region.to - region.from) as usize));
        }
        let end = frames(self.graph.project.end());
        let settled = self.quiet > frames(0.25) || at > end + frames(self.graph.tail);
        (at < end || !settled).then_some(BLOCK)
    }

    /// The next block, or `None` at the end.
    pub fn advance(&mut self) -> Option<&[Frame]> {
        self.follow();
        let count = self.room()?;
        let block = &mut self.block[..count];
        self.graph.render(&self.live.store, block);
        if let Some((old, done)) = &mut self.leaving {
            let before = &mut self.old[..count];
            old.render(&self.live.store, before);
            for (new, old) in block.iter_mut().zip(before.iter()) {
                let t = (*done as f32 / BLEND as f32).min(1.0);
                for (new, old) in new.iter_mut().zip(old) {
                    *new = old + (*new - old) * t;
                }
                *done += 1;
            }
            if *done >= BLEND {
                self.leaving = None;
            }
        }
        self.guard.process(block);
        if self.opening < 1.0 {
            for frame in block.iter_mut() {
                *frame = frame.map(|sample| sample * self.opening);
                self.opening = (self.opening + 1.0 / EDGE).min(1.0);
            }
        }
        let loud = block.iter().flatten().any(|sample| sample.abs() > SILENCE);
        let after = self.graph.at > frames(self.graph.project.end());
        self.quiet = if after && !loud {
            self.quiet + count as i64
        } else {
            0
        };
        Some(block)
    }
}

impl Stream for Mixer {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        self.look_ahead();
        match self.advance() {
            Some(block) => {
                out.extend_from_slice(block.as_flattened());
                true
            }
            None => false,
        }
    }

    fn seek(&mut self, seconds: f32) -> bool {
        self.go_to(frames(f64::from(seconds)));
        true
    }

    fn ahead(&self) -> f32 {
        AHEAD
    }

    fn moment(&self, seconds: f32) -> f32 {
        match self.region {
            Some(region) if region.looped && f64::from(seconds) >= region.to => {
                let round = region.to - region.from;
                (region.from + (f64::from(seconds) - region.from) % round) as f32
            }
            _ => seconds,
        }
    }

    fn length(&self) -> Option<f32> {
        Some(self.graph.project.end() as f32)
    }
}

/// Reads what will be heard soon, on a thread of its own. If the disk is slow or busy it is waited
/// for there, and the player finds everything in memory. The thread ends with the mixer.
struct Scout {
    wishes: Sender<(Arc<Pcm>, i64, i64)>,
}

impl Scout {
    fn new() -> Self {
        let (wishes, inbox) = channel::<(Arc<Pcm>, i64, i64)>();
        let work = move || {
            let mut scratch = Vec::new();
            for (pcm, from, count) in inbox {
                pcm.fetch(from, count, &mut scratch);
            }
        };
        // Without it everything still plays.
        let _ = thread::Builder::new().name("scout".into()).spawn(work);
        Self { wishes }
    }

    /// Asks for what the project plays between two frames.
    fn fetch(&self, project: &Project, store: &Store, from: i64, to: i64) {
        let heard = project
            .tracks
            .iter()
            .filter(|track| project.is_heard(track));
        for clip in heard.flat_map(|track| &track.clips) {
            let start = frames(clip.start);
            let length = frames(clip.end()) - start;
            let (first, last) = ((from - start).max(0), (to - start).min(length));
            if first >= last {
                continue;
            }
            let inside = if clip.reverse { length - last } else { first };
            let wish = match Source::of(clip, store) {
                Source::Ready(pcm) => (pcm, frames(clip.from / clip.speed) + inside, last - first),
                Source::Rough(pcm) => (
                    pcm,
                    frames(clip.from) + (inside as f64 * clip.speed) as i64,
                    ((last - first) as f64 * clip.speed) as i64 + 2,
                ),
                Source::Missing => continue,
            };
            let _ = self.wishes.send(wish);
        }
    }
}

/// Leaves the mix alone until it would clip, and then turns both sides down together.
pub(crate) struct Guard {
    gain: f32,
}

impl Default for Guard {
    fn default() -> Self {
        Self { gain: 1.0 }
    }
}

impl Guard {
    const CEILING: f32 = 0.99;

    pub(crate) fn process(&mut self, block: &mut [Frame]) {
        /// Per frame: back to normal in about a fifth of a second.
        const RECOVERY: f32 = 1.2e-4;
        for frame in block {
            let peak = frame[0].abs().max(frame[1].abs());
            self.gain += (1.0 - self.gain) * RECOVERY;
            if peak * self.gain > Self::CEILING {
                self.gain = Self::CEILING / peak;
            }
            *frame = frame.map(|sample| sample * self.gain);
        }
    }
}

/// One arrangement at one moment.
struct Graph {
    project: Arc<Project>,
    skeleton: Project,
    at: i64,
    tracks: Vec<TrackNode>,
    effects: Effects,
    volume: f32,
    tail: f64,
    /// Up to where the recordings were asked for.
    fetched: i64,
}

impl Graph {
    fn new(project: Arc<Project>, store: &Store, at: i64) -> Self {
        let mut graph = Self {
            skeleton: project.skeleton(),
            at,
            tracks: project
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| project.is_heard(track) && !track.clips.is_empty())
                .map(|(index, track)| TrackNode::new(index, track, at))
                .collect(),
            effects: Effects::new(&project.effects),
            volume: project.volume,
            tail: longest_tail(&project),
            fetched: at,
            project,
        };
        for track in &mut graph.tracks {
            track.prime(&graph.project, store);
        }
        let mut lead = vec![[0.0; 2]; graph.effects.latency];
        for part in lead.chunks_mut(BLOCK) {
            graph.mix(store, part);
            graph.effects.process(part);
        }
        graph
    }

    /// Takes over levels and settings of the same arrangement. False if it is another one.
    fn adopt(&mut self, project: &Arc<Project>) -> bool {
        if project.skeleton() != self.skeleton {
            return false;
        }
        for node in &mut self.tracks {
            node.adopt(&project.tracks[node.index]);
        }
        self.effects.adopt(&project.effects);
        self.tail = longest_tail(project);
        self.project = project.clone();
        true
    }

    fn render(&mut self, store: &Store, out: &mut [Frame]) {
        self.mix(store, out);
        self.effects.process(out);
        ramp(&mut self.volume, self.project.volume, out);
        self.at += out.len() as i64;
    }

    fn mix(&mut self, store: &Store, out: &mut [Frame]) {
        out.fill([0.0; 2]);
        for track in &mut self.tracks {
            track.render(&self.project, store, out);
        }
    }
}

fn longest_tail(project: &Project) -> f64 {
    let tail = |effects: &[EffectConfig]| f64::from(tail_seconds(effects));
    let track = |track: &Track| {
        let clips = track.clips.iter().map(|clip| tail(&clip.effects));
        tail(&track.effects) + clips.fold(0.0, f64::max)
    };
    let tracks = project.tracks.iter().map(track).fold(0.0, f64::max);
    (tail(&project.effects) + tracks).min(LONGEST_TAIL)
}

/// Moves a level to where it should be within one block.
fn ramp(level: &mut f32, target: f32, audio: &mut [Frame]) {
    let from = *level;
    if from == 1.0 && target == 1.0 {
        return;
    }
    let step = (target - from) / audio.len().max(1) as f32;
    for (i, frame) in audio.iter_mut().enumerate() {
        let gain = from + step * (i + 1) as f32;
        *frame = frame.map(|sample| sample * gain);
    }
    *level = target;
}

/// A chain for each ear. Does nothing if every effect is off.
pub(crate) struct Effects {
    chains: Option<[Chain; 2]>,
    pub(crate) config: Vec<EffectConfig>,
    pub(crate) latency: usize,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Effects {
    pub(crate) fn new(config: &[EffectConfig]) -> Self {
        let used = config.iter().any(|effect| effect.enabled);
        let chains = used.then(|| Chain::stereo(RATE as f32, config));
        Self {
            latency: chains.as_ref().map_or(0, |[left, _]| left.latency()),
            chains,
            config: config.to_vec(),
            left: Vec::new(),
            right: Vec::new(),
        }
    }

    pub(crate) fn is_used(&self) -> bool {
        self.chains.is_some()
    }

    pub(crate) fn adopt(&mut self, config: &[EffectConfig]) {
        let Some(chains) = &mut self.chains else {
            self.config = config.to_vec();
            return;
        };
        for (index, (old, new)) in self.config.iter().zip(config).enumerate() {
            for (id, &value) in &new.params {
                if old.params.get(id) != Some(&value) {
                    chains
                        .iter_mut()
                        .for_each(|chain| chain.set_param(index, id, value));
                }
            }
        }
        self.config = config.to_vec();
    }

    pub(crate) fn process(&mut self, audio: &mut [Frame]) {
        let Some([left, right]) = &mut self.chains else {
            return;
        };
        self.left.clear();
        self.left.extend(audio.iter().map(|frame| frame[0]));
        self.right.clear();
        self.right.extend(audio.iter().map(|frame| frame[1]));
        left.process(&mut self.left);
        right.process(&mut self.right);
        for (frame, (left, right)) in audio.iter_mut().zip(self.left.iter().zip(&self.right)) {
            *frame = [*left, *right];
        }
    }
}

struct TrackNode {
    index: usize,
    /// What is read next. Ahead of what is heard by the lag of all effects after it.
    cursor: i64,
    clips: Vec<ClipNode>,
    effects: Effects,
    sides: Frame,
    scratch: Vec<Frame>,
}

/// Level of each side. In the middle both are at full level.
fn sides(track: &Track) -> Frame {
    [
        track.volume * (1.0 - track.pan).min(1.0),
        track.volume * (1.0 + track.pan).min(1.0),
    ]
}

impl TrackNode {
    fn new(index: usize, track: &Track, at: i64) -> Self {
        Self {
            index,
            cursor: at,
            clips: Vec::new(),
            effects: Effects::new(&track.effects),
            sides: sides(track),
            scratch: Vec::new(),
        }
    }

    fn adopt(&mut self, track: &Track) {
        self.effects.adopt(&track.effects);
        for node in &mut self.clips {
            node.effects.adopt(&track.clips[node.index].effects);
        }
    }

    fn prime(&mut self, project: &Project, store: &Store) {
        let mut left = self.effects.latency;
        while left > 0 {
            let count = left.min(BLOCK);
            self.gather(&project.tracks[self.index], store, count);
            left -= count;
        }
    }

    /// Leaves the next `count` frames of the track, with its effects, in `scratch`.
    fn gather(&mut self, track: &Track, store: &Store, count: usize) {
        self.scratch.clear();
        self.scratch.resize(count, [0.0; 2]);
        let end = self.cursor + count as i64;
        for (index, clip) in track.clips.iter().enumerate() {
            let is_due = frames(clip.start) < end && frames(clip.end()) > self.cursor;
            if is_due && !self.clips.iter().any(|node| node.index == index) {
                self.clips
                    .push(ClipNode::new(index, track, store, self.cursor));
            }
        }
        let (cursor, scratch) = (self.cursor, &mut self.scratch);
        self.clips
            .retain_mut(|node| node.render(&track.clips[node.index], cursor, scratch));
        self.effects.process(&mut self.scratch);
        self.cursor = end;
    }

    fn render(&mut self, project: &Project, store: &Store, out: &mut [Frame]) {
        let track = &project.tracks[self.index];
        self.gather(track, store, out.len());
        let (from, to) = (self.sides, sides(track));
        let step = 1.0 / out.len() as f32;
        for (i, (out, frame)) in out.iter_mut().zip(&self.scratch).enumerate() {
            let t = (i + 1) as f32 * step;
            out[0] += frame[0] * (from[0] + (to[0] - from[0]) * t);
            out[1] += frame[1] * (from[1] + (to[1] - from[1]) * t);
        }
        self.sides = to;
    }
}

enum Source {
    /// At the right speed and pitch.
    Ready(Arc<Pcm>),
    /// The plain recording, played faster or slower until the right one has been made.
    Rough(Arc<Pcm>),
    Missing,
}

impl Source {
    fn of(clip: &Clip, store: &Store) -> Self {
        let name = Store::variant(&clip.media, clip.speed, clip.pitch);
        let plain = || store.begun(&clip.media);
        let ready = if name == clip.media {
            plain()
        } else {
            store.get(&name)
        };
        match ready {
            Some(pcm) => Source::Ready(pcm),
            None => plain().map_or(Source::Missing, Source::Rough),
        }
    }
}

struct ClipNode {
    index: usize,
    source: Source,
    effects: Effects,
    start: i64,
    length: i64,
    /// Until the echo of the effects is over.
    end: i64,
    /// Whether the clip starts and ends with a tiny fade.
    edges: (bool, bool),
    gain: f32,
    /// Only there while the clip has a filter or a bass line.
    tone: Option<Box<Tone>>,
    audio: Vec<Frame>,
}

impl ClipNode {
    fn new(index: usize, track: &Track, store: &Store, cursor: i64) -> Self {
        let clip = &track.clips[index];
        let others = || track.clips.iter();
        let edges = (
            !others().any(|other| other.runs_into(clip)),
            !others().any(|other| clip.runs_into(other)),
        );
        let start = frames(clip.start);
        let length = (frames(clip.end()) - start).max(1);
        let effects = Effects::new(&clip.effects);
        let tail = if effects.chains.is_some() {
            f64::from(tail_seconds(&clip.effects)).min(LONGEST_TAIL)
        } else {
            0.0
        };
        let mut node = Self {
            index,
            source: Source::of(clip, store),
            effects,
            start,
            length,
            end: start + length + frames(tail),
            edges,
            gain: clip.gain,
            tone: None,
            audio: Vec::new(),
        };
        let mut at = cursor;
        let ready = cursor + node.effects.latency as i64;
        while at < ready {
            let count = ((ready - at) as usize).min(BLOCK);
            node.read(clip, at, count);
            node.effects.process(&mut node.audio);
            at += count as i64;
        }
        node
    }

    /// Adds the clip to `out`, which starts at `at`. False once it is over.
    fn render(&mut self, clip: &Clip, at: i64, out: &mut [Frame]) -> bool {
        self.read(clip, at + self.effects.latency as i64, out.len());
        self.effects.process(&mut self.audio);
        ramp(&mut self.gain, clip.gain, &mut self.audio);
        if clip.sweep.is_empty() && clip.bass.is_empty() {
            self.tone = None;
        } else {
            let tone = self.tone.get_or_insert_default();
            tone.process(clip, (at - self.start) as f64 / RATE, &mut self.audio);
        }
        let plain = clip.points.is_empty() && clip.fade_in <= 0.0 && clip.fade_out <= 0.0;
        for (i, (out, frame)) in out.iter_mut().zip(&self.audio).enumerate() {
            let level = if plain {
                1.0
            } else {
                let seconds = (at + i as i64 - self.start) as f64 / RATE;
                clip.envelope(seconds.max(0.0))
            };
            out[0] += frame[0] * level;
            out[1] += frame[1] * level;
        }
        at + (out.len() as i64) < self.end
    }

    /// Leaves `count` frames of the plain clip, from `at` on, in `audio`.
    fn read(&mut self, clip: &Clip, at: i64, count: usize) {
        self.audio.clear();
        self.audio.resize(count, [0.0; 2]);
        let first = (at - self.start).max(0);
        let last = (at + count as i64 - self.start).min(self.length);
        if last <= first {
            return;
        }
        let offset = (first + self.start - at) as usize;
        let audio = &mut self.audio[offset..offset + (last - first) as usize];
        // Where these frames lie in the stretch that the clip shows.
        let inside = if clip.reverse {
            self.length - last
        } else {
            first
        };
        match &self.source {
            Source::Ready(pcm) => pcm.read(frames(clip.from / clip.speed) + inside, audio),
            Source::Rough(pcm) => read_rough(pcm, clip, inside, audio),
            Source::Missing => {}
        }
        if clip.reverse {
            audio.reverse();
        }
        for (i, frame) in audio.iter_mut().enumerate() {
            let from_start = (first + i as i64) as f32;
            let to_end = (self.length - 1 - first - i as i64) as f32;
            let mut level = 1.0f32;
            if self.edges.0 {
                level = level.min(from_start / EDGE);
            }
            if self.edges.1 {
                level = level.min(to_end / EDGE);
            }
            if level < 1.0 {
                *frame = frame.map(|sample| sample * level);
            }
        }
    }
}

fn read_rough(pcm: &Pcm, clip: &Clip, inside: i64, audio: &mut [Frame]) {
    let start = clip.from * RATE + inside as f64 * clip.speed;
    let first = start.floor();
    let mut source = vec![[0.0; 2]; (audio.len() as f64 * clip.speed) as usize + 3];
    pcm.read(first as i64, &mut source);
    for (i, frame) in audio.iter_mut().enumerate() {
        let at = start - first + i as f64 * clip.speed;
        let index = at as usize;
        let t = (at - index as f64) as f32;
        let (a, b) = (source[index], source[index + 1]);
        *frame = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    }
}
