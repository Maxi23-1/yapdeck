//! A project that is being worked on.

use super::{
    lines::{self, CLOSE},
    sounds::{Recipe, Turn},
    tune::{part_of, Run, Tune},
    whole, Error, Extra, Names,
};
use crate::{Clip, Line, Media, PartOf, Project, Track};
use yapdeck_dsp::EffectConfig;

/// Colours for new tracks, in the order in which the window hands them out.
const COLORS: [u8; 12] = [9, 6, 2, 4, 1, 8, 5, 0, 7, 3, 10, 11];

pub struct Edit<'a> {
    pub project: Project,
    pub extras: Vec<Extra>,
    names: &'a Names,
    new_id: &'a mut dyn FnMut() -> String,
}

/// What happens to a song over some time. The moments are seconds of the project.
#[derive(Clone, Debug, Default)]
pub struct Moves {
    pub volume: Line,
    pub bass: Line,
    pub sweep: Line,
    /// Only on the voice, the drums, the bass and the rest, if they are apart.
    pub parts: [Line; 4],
    /// Only on songs whose parts are not apart.
    pub whole: Line,
}

impl<'a> Edit<'a> {
    pub fn new(project: &Project, names: &'a Names, new_id: &'a mut dyn FnMut() -> String) -> Self {
        Self {
            project: project.clone(),
            extras: Vec::new(),
            names,
            new_id,
        }
    }

    pub fn run(&self, id: &str) -> Result<Run, Error> {
        Run::of(&self.project, id).ok_or(Error::Gone)
    }

    fn clips(&mut self) -> impl Iterator<Item = &mut Clip> {
        self.project
            .tracks
            .iter_mut()
            .flat_map(|track| &mut track.clips)
    }

    pub fn clip(&self, id: &str) -> Option<&Clip> {
        let mut clips = self.project.tracks.iter().flat_map(|track| &track.clips);
        clips.find(|clip| clip.id == id)
    }

    pub fn each(&mut self, run: &Run, mut change: impl FnMut(&mut Clip)) {
        for clip in self.clips().filter(|clip| run.ids.contains(&clip.id)) {
            change(clip);
        }
    }

    fn each_part(&mut self, run: &Run, mut change: impl FnMut(&mut Clip, Option<u8>)) {
        for id in &run.ids {
            let media = self.clip(id).map(|clip| clip.media.clone());
            let part = media.and_then(|media| part_of(&self.project, &media));
            if let Some(clip) = self.clips().find(|clip| clip.id == *id) {
                change(clip, part);
            }
        }
    }

    /// What is left of a run, as seen from its last clip.
    fn left_of(&self, run: &Run) -> Result<Run, Error> {
        let left = run.ids.iter().filter_map(|id| self.clip(id));
        let last = left.max_by(|a, b| a.end().total_cmp(&b.end()));
        self.run(&last.ok_or(Error::TooShort)?.id)
    }

    /// Keeps only what a run plays between two times. What it faded in and out by is up to others now.
    pub fn trim(&mut self, run: &Run, from: f64, to: f64) -> Result<Run, Error> {
        let (from, to) = (whole(from), whole(to));
        for track in &mut self.project.tracks {
            track.clips.retain_mut(|clip| {
                if !run.ids.contains(&clip.id) {
                    return true;
                }
                let (a, b) = (from.max(clip.start), to.min(clip.end()));
                if b - a < 0.002 {
                    return false;
                }
                if a > clip.start + CLOSE || b < clip.end() - CLOSE {
                    *clip = lines::slice(clip, a - clip.start, b - clip.start);
                }
                true
            });
        }
        self.left_of(run)
    }

    pub fn shift(&mut self, run: &Run, by: f64) {
        self.each(run, |clip| clip.start = whole(clip.start + by).max(0.0));
    }

    /// Plays a run faster or slower, from the same start on.
    pub fn speed(&mut self, run: &Run, factor: f64) {
        let start = run.start;
        self.each(run, |clip| {
            // The names of recordings at other speeds have four digits.
            let speed = (clip.speed * factor * 1e4).round() / 1e4;
            let after = (clip.start - start) * clip.speed / speed;
            lines::at_speed(clip, speed);
            clip.start = whole(start + after);
        });
    }

    pub fn play(&mut self, run: &Run, moves: &Moves) {
        self.each_part(run, |clip, part| {
            lines::turn(clip, &moves.volume);
            lines::filter(clip, &moves.sweep);
            match part {
                // Nobody sings that low, so there is nothing to take away.
                Some(0) => {}
                Some(2) => lines::turn(clip, &moves.bass),
                _ => lines::turn_bass(clip, &moves.bass),
            }
            let own = part.and_then(|part| moves.parts.get(usize::from(part)));
            lines::turn(clip, own.unwrap_or(&moves.whole));
        });
    }

    /// The end of a run, from a time on, becomes clips of their own with one more effect, which
    /// rings on after them.
    pub fn tail(&mut self, run: &Run, from: f64, effect: &EffectConfig) {
        let from = whole(from);
        for track in &mut self.project.tracks {
            let mut tails = Vec::new();
            for clip in &mut track.clips {
                let inside = from - clip.start;
                if !run.ids.contains(&clip.id) || inside > clip.length - 0.01 {
                    continue;
                }
                if inside < 0.01 {
                    clip.effects.push(effect.clone());
                    continue;
                }
                let mut tail = lines::slice(clip, inside, clip.length);
                *clip = lines::slice(clip, 0.0, inside);
                tail.id = (self.new_id)();
                tail.effects.push(effect.clone());
                tails.push(tail);
            }
            track.clips.extend(tails);
        }
    }

    pub fn new_id(&mut self) -> String {
        (self.new_id)()
    }

    pub fn name(&self, key: &str) -> String {
        self.names.get(key).cloned().unwrap_or_default()
    }

    /// Makes sure that a recording will be there.
    pub fn need(&mut self, recipe: Recipe) -> Media {
        let media = Media {
            id: recipe.id(),
            name: self.name(recipe.key()),
            ext: "wav".into(),
            duration: recipe.seconds(),
            part: recipe.part(),
        };
        if !self.project.media.iter().any(|known| known.id == media.id) {
            self.project.media.push(media.clone());
        }
        // Also if the project knows it, because it may have been undone and deleted.
        if !self.extras.iter().any(|extra| extra.media.id == media.id) {
            self.extras.push(Extra {
                media: media.clone(),
                recipe,
            });
        }
        media
    }

    /// Lays a made sound on the track for effects.
    pub fn sound(&mut self, recipe: Recipe, start: f64, gain: f32) -> Option<String> {
        // One that would begin before the project loses its beginning.
        let early = (-start).max(0.0);
        let media = self.need(recipe);
        if media.duration - early < 0.05 {
            return None;
        }
        let clip = Clip {
            id: self.new_id(),
            name: media.name.clone(),
            media: media.id,
            start: whole(start + early),
            length: media.duration - early,
            from: early,
            gain,
            ..Clip::default()
        };
        let id = clip.id.clone();
        let is_made = |track: &Track| {
            !track.clips.is_empty() && track.clips.iter().all(|clip| is_effect(&clip.media))
        };
        let tracks = &mut self.project.tracks;
        match tracks
            .iter_mut()
            .find(|track| is_made(track) && is_free(track, &clip))
        {
            Some(track) => track.clips.push(clip),
            None => {
                let track = Track {
                    id: (self.new_id)(),
                    name: self.names.get("effects").cloned().unwrap_or_default(),
                    color: free_color(tracks),
                    clips: vec![clip],
                    ..Track::default()
                };
                self.project.tracks.push(track);
            }
        }
        Some(id)
    }

    /// Where a run lies on top of something else, it moves to a track that sounds the same.
    pub fn make_way(&mut self, run: &Run) {
        let mut at = 0;
        while at < self.project.tracks.len() {
            let (mine, others): (Vec<Clip>, Vec<Clip>) = self.project.tracks[at]
                .clips
                .iter()
                .cloned()
                .partition(|clip| run.ids.contains(&clip.id));
            let rest = Track {
                clips: others,
                ..self.project.tracks[at].clone()
            };
            if mine.iter().all(|clip| is_free(&rest, clip)) {
                at += 1;
                continue;
            }
            let alike = |track: &Track| {
                track.id != rest.id
                    && track.volume == rest.volume
                    && track.pan == rest.pan
                    && track.effects == rest.effects
                    && (track.muted, track.solo) == (rest.muted, rest.solo)
                    && !track.clips.iter().any(|clip| is_effect(&clip.media))
            };
            let free = self
                .project
                .tracks
                .iter()
                .position(|track| alike(track) && mine.iter().all(|clip| is_free(track, clip)));
            match free {
                Some(free) => self.project.tracks[free].clips.extend(mine),
                None => {
                    let track = Track {
                        id: (self.new_id)(),
                        color: free_color(&self.project.tracks),
                        clips: mine,
                        ..rest.clone()
                    };
                    self.project.tracks.insert(at + 1, track);
                }
            }
            self.project.tracks[at] = rest;
            at += 1;
        }
    }

    /// Clips that begin at a time or after it, but for those of some runs.
    pub fn later(&self, from: f64, but: &[&Run]) -> Vec<String> {
        let clips = self.project.tracks.iter().flat_map(|track| &track.clips);
        clips
            .filter(|clip| clip.start > from - 0.001)
            .filter(|clip| !but.iter().any(|run| run.ids.contains(&clip.id)))
            .map(|clip| clip.id.clone())
            .collect()
    }

    pub fn follow(&mut self, ids: &[String], to: impl Fn(f64) -> f64) {
        for clip in self.clips().filter(|clip| ids.contains(&clip.id)) {
            clip.start = whole(to(clip.start)).max(0.0);
        }
    }

    pub fn replace(&mut self, id: &str, with: Vec<Clip>) {
        for track in &mut self.project.tracks {
            if let Some(at) = track.clips.iter().position(|clip| clip.id == id) {
                track.clips.splice(at..=at, with);
                return;
            }
        }
    }

    pub fn part(&self, media: &str) -> Option<PartOf> {
        let known = self.project.media.iter().find(|known| known.id == media)?;
        known.part.clone()
    }

    /// What a run sounds like between two times, with everything that is done to it, as one
    /// recording.
    pub fn bounce(&self, run: &Run, from: f64, to: f64, key: &'static str, turn: Turn) -> Recipe {
        let cut = |clip: &Clip| {
            let (a, b) = (from.max(clip.start), to.min(clip.end()));
            (run.ids.contains(&clip.id) && b - a > 0.002).then(|| {
                let piece = lines::slice(clip, a - clip.start, b - clip.start);
                Clip {
                    id: String::new(),
                    name: String::new(),
                    start: piece.start - from,
                    ..piece
                }
            })
        };
        let track = |track: &Track| {
            let clips: Vec<Clip> = track.clips.iter().filter_map(cut).collect();
            (!clips.is_empty()).then(|| Track {
                volume: track.volume,
                pan: track.pan,
                effects: track.effects.clone(),
                clips,
                ..Track::default()
            })
        };
        Recipe::Bounce {
            key,
            project: Box::new(Project {
                tracks: self.project.tracks.iter().filter_map(track).collect(),
                ..Project::default()
            }),
            turn,
        }
    }

    /// Tension over the `beats` beats before `landing`, up to `quiet` beats before it.
    pub fn build(
        &mut self,
        tune: &Tune,
        landing: f64,
        beats: f64,
        quiet: f64,
        rises: f32,
        rolls: f32,
    ) {
        let end = tune.time(landing - quiet);
        let seconds = whole(end - tune.time(landing - beats));
        self.sound(Recipe::Riser { seconds }, end - seconds, rises);
        if rolls > 0.0 {
            // Its last hits are the ones right before the silence.
            let roll = (beats / 2.0).clamp(2.0, 8.0) - quiet;
            let start = tune.time(landing - quiet - roll);
            let beat = (end - start) / roll;
            self.sound(Recipe::Roll { beats: roll, beat }, start, rolls);
        }
    }

    /// Takes out what a run plays between two times and pulls the rest together. Returns the clips
    /// that this makes.
    pub fn leave_out(&mut self, run: &Run, from: f64, to: f64) -> Vec<String> {
        let (from, to) = (whole(from), whole(to));
        let mut made = Vec::new();
        for track in &mut self.project.tracks {
            let mut kept = Vec::with_capacity(track.clips.len());
            for clip in track.clips.drain(..) {
                if !run.ids.contains(&clip.id) || clip.end() <= from + CLOSE {
                    kept.push(clip);
                    continue;
                }
                let is_there_before = clip.start < from - CLOSE;
                if is_there_before {
                    kept.push(lines::slice(&clip, 0.0, from - clip.start));
                }
                if clip.end() > to + CLOSE {
                    let mut rest = if clip.start < to {
                        lines::slice(&clip, to - clip.start, clip.length)
                    } else {
                        clip
                    };
                    rest.start = whole(rest.start - (to - from));
                    if is_there_before {
                        rest.id = (self.new_id)();
                        made.push(rest.id.clone());
                    }
                    kept.push(rest);
                }
            }
            track.clips = kept;
        }
        made
    }

    /// Something big lands.
    pub fn hit(&mut self, at: f64, beat: f64) {
        self.sound(Recipe::Impact { deep: true }, at, 0.8);
        let seconds = whole(beat * 8.0);
        self.sound(Recipe::Fall { seconds }, at, 0.8);
    }

    pub fn done(mut self) -> (Project, Vec<Extra>) {
        self.project.tidy();
        // Only what is of use now has to be made.
        let used = |id: &str| {
            let mut clips = self.project.tracks.iter().flat_map(|track| &track.clips);
            clips.any(|clip| clip.media == id)
        };
        self.extras.retain(|extra| used(&extra.media.id));
        (self.project, self.extras)
    }
}

pub fn is_effect(media: &str) -> bool {
    media.starts_with(Recipe::PREFIX)
}

fn is_free(track: &Track, clip: &Clip) -> bool {
    let crosses =
        |other: &Clip| other.start < clip.end() - 0.002 && clip.start < other.end() - 0.002;
    !track.clips.iter().any(crosses)
}

fn free_color(tracks: &[Track]) -> u8 {
    let is_free = |color: &u8| !tracks.iter().any(|track| track.color == *color);
    COLORS
        .into_iter()
        .find(is_free)
        .unwrap_or((tracks.len() % COLORS.len()) as u8)
}
