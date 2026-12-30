//! What the user arranges: tracks with clips of audio. Times are in seconds.

use serde::{Deserialize, Serialize};
use yapdeck_dsp::EffectConfig;

/// Longest project, in seconds.
const LONGEST: f64 = 3.0 * 3600.0;
const MOST_TRACKS: usize = 32;
const MOST_CLIPS: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// The library sound that is being edited, if it is one.
    pub sound: Option<String>,
    pub tracks: Vec<Track>,
    pub media: Vec<Media>,
    /// Level of the whole mix.
    pub volume: f32,
    /// On the whole mix.
    pub effects: Vec<EffectConfig>,
    /// What the window draws beats and bars by. The mixer does not care.
    pub tempo: Option<Tempo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tempo {
    pub bpm: f64,
    /// Where the first bar begins.
    pub start: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub color: u8,
    pub volume: f32,
    /// -1 is left, 1 is right.
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    pub effects: Vec<EffectConfig>,
    pub clips: Vec<Clip>,
}

/// A stretch of a recording, placed on a track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Clip {
    pub id: String,
    pub name: String,
    pub media: String,
    /// On the track.
    pub start: f64,
    /// Heard length, so after the change of speed.
    pub length: f64,
    /// Where the stretch begins in the recording, at the recording's own speed.
    pub from: f64,
    pub speed: f64,
    /// Semitones.
    pub pitch: f64,
    pub reverse: bool,
    pub gain: f32,
    pub fade_in: f64,
    pub fade_out: f64,
    /// The volume line: moments after the start of the clip, and the level at each.
    pub points: Line,
    /// The filter line. Above 0 the low sounds go, below 0 the high ones, and 1 and -1 leave little.
    pub sweep: Line,
    /// The bass line: how much of the low sounds is left.
    pub bass: Line,
    pub effects: Vec<EffectConfig>,
}

/// Moments after the start of a clip, and a value at each. Straight in between.
pub type Line = Vec<(f64, f32)>;

/// The value of a line at a moment. `rest` is what an empty one means.
pub(crate) fn line_at(line: &[(f64, f32)], at: f64, rest: f32) -> f32 {
    let next = line.partition_point(|point| point.0 <= at);
    match (next.checked_sub(1).map(|i| line[i]), line.get(next)) {
        (Some((t0, a)), Some(&(t1, b))) => a + (b - a) * ((at - t0) / (t1 - t0)) as f32,
        (Some((_, value)), None) | (None, Some(&(_, value))) => value,
        (None, None) => rest,
    }
}

/// What a recording is a part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartOf {
    /// The recording that was taken apart.
    pub song: String,
    /// 0 is the voice, then come the drums, the bass and the rest.
    pub part: u8,
}

/// A recording that clips are cut from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Media {
    pub id: String,
    pub name: String,
    /// The file is `<id>.<ext>` in the project's folder.
    pub ext: String,
    pub duration: f64,
    /// Set if it is only the voice, the drums, the bass or the rest of a song.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<PartOf>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            sound: None,
            tracks: Vec::new(),
            media: Vec::new(),
            volume: 1.0,
            effects: Vec::new(),
            tempo: None,
        }
    }
}

impl Default for Track {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            color: 0,
            volume: 1.0,
            pan: 0.0,
            muted: false,
            solo: false,
            effects: Vec::new(),
            clips: Vec::new(),
        }
    }
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            media: String::new(),
            start: 0.0,
            length: 0.0,
            from: 0.0,
            speed: 1.0,
            pitch: 0.0,
            reverse: false,
            gain: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            points: Vec::new(),
            sweep: Vec::new(),
            bass: Vec::new(),
            effects: Vec::new(),
        }
    }
}

impl Clip {
    pub fn end(&self) -> f64 {
        self.start + self.length
    }

    /// Whether `next` goes on exactly where this one stops, as after a cut in two.
    pub(crate) fn runs_into(&self, next: &Clip) -> bool {
        const CLOSE: f64 = 0.000_05;
        let (from, to) = if self.reverse {
            (self.from, next.from + next.length * next.speed)
        } else {
            (self.from + self.length * self.speed, next.from)
        };
        self.media == next.media
            && (self.speed, self.pitch, self.reverse) == (next.speed, next.pitch, next.reverse)
            && (self.end() - next.start).abs() < CLOSE
            && (from - to).abs() < CLOSE
    }

    /// Level at `at` seconds after the start, before the clip's own gain.
    pub(crate) fn envelope(&self, at: f64) -> f32 {
        let ease = |t: f64| (t * t * (3.0 - 2.0 * t)) as f32;
        let mut level = line_at(&self.points, at, 1.0);
        if at < self.fade_in {
            level *= ease((at / self.fade_in).max(0.0));
        }
        let left = self.length - at;
        if left < self.fade_out {
            level *= ease((left / self.fade_out).max(0.0));
        }
        level
    }
}

impl Project {
    /// Where the last clip ends.
    pub fn length(&self) -> f64 {
        let clips = self.tracks.iter().flat_map(|track| &track.clips);
        clips.map(Clip::end).fold(0.0, f64::max)
    }

    /// Where the last clip ends that can be heard.
    pub fn end(&self) -> f64 {
        let tracks = self.tracks.iter().filter(|track| self.is_heard(track));
        let end = tracks.flat_map(|track| &track.clips).map(Clip::end);
        let end = end.fold(0.0, f64::max);
        if end > 0.0 {
            end
        } else {
            self.length()
        }
    }

    pub fn is_heard(&self, track: &Track) -> bool {
        !track.muted && (track.solo || !self.tracks.iter().any(|other| other.solo))
    }

    /// Puts numbers that would break the mixer back into range. The window sends projects and they
    /// are read from disk, so neither is taken at its word.
    pub fn tidy(&mut self) {
        let time = |value: &mut f64, least: f64| {
            *value = if value.is_finite() {
                value.clamp(least, LONGEST)
            } else {
                least
            };
        };
        let level = |value: &mut f32| {
            *value = if value.is_finite() {
                value.clamp(0.0, 10.0)
            } else {
                1.0
            };
        };
        level(&mut self.volume);
        self.tempo = self
            .tempo
            .filter(|tempo| (1.0..=1000.0).contains(&tempo.bpm) && tempo.start.is_finite());
        self.tracks.truncate(MOST_TRACKS);
        for track in &mut self.tracks {
            level(&mut track.volume);
            track.pan = if track.pan.is_finite() {
                track.pan.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            track.clips.truncate(MOST_CLIPS);
            for clip in &mut track.clips {
                time(&mut clip.start, 0.0);
                time(&mut clip.length, 0.0);
                time(&mut clip.from, 0.0);
                time(&mut clip.fade_in, 0.0);
                time(&mut clip.fade_out, 0.0);
                clip.fade_in = clip.fade_in.min(clip.length);
                clip.fade_out = clip.fade_out.min(clip.length);
                level(&mut clip.gain);
                clip.speed = if clip.speed.is_finite() {
                    clip.speed.clamp(0.1, 10.0)
                } else {
                    1.0
                };
                clip.pitch = if clip.pitch.is_finite() {
                    clip.pitch.clamp(-36.0, 36.0)
                } else {
                    0.0
                };
                for point in clip.points.iter_mut().chain(&mut clip.bass) {
                    level(&mut point.1);
                }
                for point in &mut clip.sweep {
                    point.1 = if point.1.is_finite() {
                        point.1.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                }
                for line in [&mut clip.points, &mut clip.sweep, &mut clip.bass] {
                    line.iter_mut().for_each(|point| time(&mut point.0, 0.0));
                    line.sort_by(|a, b| a.0.total_cmp(&b.0));
                }
            }
            track.clips.retain(|clip| clip.length > 0.0);
            track.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
    }

    /// Everything that needs the mixer to start afresh. What is left out can change while it plays.
    pub(crate) fn skeleton(&self) -> Project {
        let effects = |effects: &[EffectConfig]| -> Vec<EffectConfig> {
            let blank = |effect: &EffectConfig| EffectConfig {
                params: effect.params.keys().map(|id| (id.clone(), 0.0)).collect(),
                ..effect.clone()
            };
            effects.iter().map(blank).collect()
        };
        Project {
            tracks: self
                .tracks
                .iter()
                .map(|track| Track {
                    id: track.id.clone(),
                    muted: !self.is_heard(track),
                    effects: effects(&track.effects),
                    clips: track
                        .clips
                        .iter()
                        .map(|clip| Clip {
                            name: String::new(),
                            gain: 1.0,
                            fade_in: 0.0,
                            fade_out: 0.0,
                            points: Vec::new(),
                            sweep: Vec::new(),
                            bass: Vec::new(),
                            effects: effects(&clip.effects),
                            ..clip.clone()
                        })
                        .collect(),
                    ..Track::default()
                })
                .collect(),
            effects: effects(&self.effects),
            ..Project::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(start: f64, length: f64, from: f64) -> Clip {
        Clip {
            media: "m".into(),
            start,
            length,
            from,
            ..Clip::default()
        }
    }

    #[test]
    fn halves_of_a_cut_clip_run_into_each_other() {
        assert!(clip(1.0, 2.0, 0.5).runs_into(&clip(3.0, 1.0, 2.5)));
        assert!(!clip(1.0, 2.0, 0.5).runs_into(&clip(3.0, 1.0, 2.6)));
        assert!(!clip(1.0, 2.0, 0.5).runs_into(&clip(3.1, 1.0, 2.5)));
        let backwards = |clip: Clip| Clip {
            reverse: true,
            speed: 2.0,
            ..clip
        };
        assert!(backwards(clip(0.0, 1.0, 4.0)).runs_into(&backwards(clip(1.0, 1.0, 2.0))));
    }

    #[test]
    fn envelopes_combine_the_line_and_the_fades() {
        let clip = Clip {
            length: 4.0,
            fade_in: 1.0,
            fade_out: 1.0,
            points: vec![(1.0, 1.0), (3.0, 0.5)],
            ..Clip::default()
        };
        assert_eq!(clip.envelope(0.0), 0.0);
        assert_eq!(clip.envelope(0.5), 0.5);
        assert_eq!(clip.envelope(2.0), 0.75);
        assert_eq!(clip.envelope(3.5), 0.25);
        assert_eq!(clip.envelope(4.0), 0.0);
        let plain = Clip {
            length: 10.0,
            ..Clip::default()
        };
        assert_eq!(plain.envelope(9.0), 1.0);
    }

    #[test]
    fn odd_numbers_are_put_right() {
        let mut project = Project {
            tempo: Some(Tempo {
                bpm: 0.0,
                start: 0.0,
            }),
            volume: f32::NAN,
            tracks: vec![Track {
                clips: vec![
                    clip(5.0, 1.0, 0.0),
                    clip(f64::NAN, 2.0, -3.0),
                    clip(0.0, 0.0, 0.0),
                ],
                pan: 9.0,
                ..Track::default()
            }],
            ..Project::default()
        };
        project.tidy();
        assert_eq!((project.volume, project.tracks[0].pan), (1.0, 1.0));
        let starts: Vec<f64> = project.tracks[0].clips.iter().map(|c| c.start).collect();
        assert_eq!(starts, [0.0, 5.0]);
        assert_eq!(project.length(), 6.0);
        assert_eq!(project.tempo, None);
    }

    #[test]
    fn solo_silences_the_others() {
        let track = |muted, solo| Track {
            muted,
            solo,
            ..Track::default()
        };
        let project = Project {
            tracks: vec![track(false, false), track(false, true), track(true, true)],
            ..Project::default()
        };
        let heard: Vec<bool> = project.tracks.iter().map(|t| project.is_heard(t)).collect();
        assert_eq!(heard, [false, true, false]);
    }
}
