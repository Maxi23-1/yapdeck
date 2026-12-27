//! A song where it lies on the timeline: which clips it is made of, and when its beats are heard.

use crate::{Clip, Project};
use yapdeck_beat::{Label, Section, Song};

/// Below this the beat is a guess.
const SURE: f32 = 0.25;
/// Fewer than these are no pulse.
const LEAST_BEATS: usize = 16;
pub const BAR: usize = 4;

/// Clips that are heard as one song: its voice, drums and so on, and the pieces it was cut into, as
/// long as nothing is missing between them.
#[derive(Clone, Debug)]
pub struct Run {
    pub ids: Vec<String>,
    pub start: f64,
    pub end: f64,
    /// Any of the clips. All of them have the same moment of the song at the same time.
    pub lead: Clip,
    pub has_parts: bool,
}

/// The song that a recording is, or is a part of.
pub fn song_of<'a>(project: &'a Project, media: &'a str) -> &'a str {
    let known = project.media.iter().find(|known| known.id == media);
    let part = known.and_then(|known| known.part.as_ref());
    part.map_or(media, |part| part.song.as_str())
}

/// 0 is the voice, then drums, bass and the rest. `None` for a whole song.
pub fn part_of(project: &Project, media: &str) -> Option<u8> {
    let known = project.media.iter().find(|known| known.id == media)?;
    known.part.as_ref().map(|part| part.part)
}

/// Where the recording would have to begin on the timeline.
fn origin(clip: &Clip) -> f64 {
    if clip.reverse {
        clip.start + clip.length + clip.from / clip.speed
    } else {
        clip.start - clip.from / clip.speed
    }
}

impl Run {
    pub fn of(project: &Project, id: &str) -> Option<Self> {
        let mut all = project.tracks.iter().flat_map(|track| &track.clips);
        let lead = all.find(|clip| clip.id == id)?;
        let song = song_of(project, &lead.media);
        let mut same: Vec<&Clip> = project
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| {
                clip.reverse == lead.reverse
                    && (clip.speed - lead.speed).abs() < 1e-9
                    && (origin(clip) - origin(lead)).abs() < 0.002
                    && song_of(project, &clip.media) == song
            })
            .collect();
        same.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut run: Vec<&Clip> = Vec::new();
        let mut end = f64::NEG_INFINITY;
        for clip in same {
            if clip.start > end + 0.02 {
                if run.iter().any(|clip| clip.id == lead.id) {
                    break;
                }
                run.clear();
            }
            end = end.max(clip.end());
            run.push(clip);
        }
        Some(Self {
            ids: run.iter().map(|clip| clip.id.clone()).collect(),
            start: run.first()?.start,
            end,
            lead: lead.clone(),
            has_parts: part_of(project, &lead.media).is_some(),
        })
    }

    pub fn length(&self) -> f64 {
        self.end - self.start
    }

    /// When a moment of the recording is heard.
    pub fn when(&self, moment: f64) -> f64 {
        let way = moment / self.lead.speed;
        origin(&self.lead) + if self.lead.reverse { -way } else { way }
    }

    /// The moment of the recording that is heard at a time.
    pub fn moment(&self, time: f64) -> f64 {
        let way = (time - origin(&self.lead)) * self.lead.speed;
        if self.lead.reverse {
            -way
        } else {
            way
        }
    }

    /// The beats and parts of its song, as long as it lies here and goes this fast.
    pub fn tune(&self, song: &Song) -> Option<Tune> {
        if song.sure < SURE || song.beats.len() < LEAST_BEATS {
            return None;
        }
        let when = |moment: f64| self.when(moment);
        let mut beats: Vec<f64> = song.beats.iter().map(|at| when(f64::from(*at))).collect();
        let mut first = song.downbeat % BAR;
        if self.lead.reverse {
            beats.reverse();
            first = (song.beats.len() - 1 - first) % BAR;
        }
        Some(Tune {
            beats,
            first,
            sections: self.sections(song),
            heard: self.heard(song),
        })
    }

    pub fn sections(&self, song: &Song) -> Vec<Section> {
        let mut sections: Vec<Section> = song
            .sections
            .iter()
            .map(|section| {
                let (a, b) = (self.when(section.from), self.when(section.to));
                Section {
                    from: a.min(b),
                    to: a.max(b),
                    ..*section
                }
            })
            .collect();
        sections.sort_by(|a, b| a.from.total_cmp(&b.from));
        sections
    }

    /// Where there is something to hear, of what the clips show.
    pub fn heard(&self, song: &Song) -> (f64, f64) {
        let (a, b) = (self.when(song.start), self.when(song.end));
        let (from, to) = (a.min(b).max(self.start), a.max(b).min(self.end));
        if to - from > 0.5 {
            (from, to)
        } else {
            (self.start, self.end)
        }
    }

    /// Even beats for a song without any: a bar of them ends with it, or one begins with it.
    pub fn even(&self, song: Option<&Song>, beat: f64, from_end: bool) -> Tune {
        let heard = song.map_or((self.start, self.end), |song| self.heard(song));
        let count = ((heard.1 - heard.0) / beat).floor().max(0.0) as usize;
        let count = count / BAR * BAR;
        let first = if from_end {
            heard.1 - count as f64 * beat
        } else {
            heard.0
        };
        Tune {
            beats: (0..=count.max(1))
                .map(|n| first + n as f64 * beat)
                .collect(),
            first: 0,
            sections: song.map_or(Vec::new(), |song| self.sections(song)),
            heard,
        }
    }
}

/// When everything in a song is heard, in seconds of the project.
#[derive(Clone, Debug)]
pub struct Tune {
    pub beats: Vec<f64>,
    /// The first beat that opens a bar.
    pub first: usize,
    pub sections: Vec<Section>,
    /// What there is to hear of it.
    pub heard: (f64, f64),
}

impl Tune {
    /// When a beat is, also between two of them and past both ends.
    pub fn time(&self, beat: f64) -> f64 {
        let last = self.beats.len() - 1;
        let at = beat.floor().clamp(0.0, (last - 1) as f64) as usize;
        let (a, b) = (self.beats[at], self.beats[at + 1]);
        if beat < 0.0 || beat > last as f64 {
            // Past the ends it goes on as fast as over the last few beats, not as over just one.
            let count = last.min(16);
            let (edge, step) = if beat < 0.0 {
                (0, (self.beats[count] - self.beats[0]) / count as f64)
            } else {
                let from = self.beats[last - count];
                (last, (self.beats[last] - from) / count as f64)
            };
            return self.beats[edge] + (beat - edge as f64) * step;
        }
        a + (b - a) * (beat - at as f64)
    }

    /// The beat at a time, with its fraction.
    pub fn beat(&self, time: f64) -> f64 {
        let last = self.beats.len() - 1;
        let next = self.beats.partition_point(|beat| *beat <= time);
        if next == 0 || next > last {
            let edge = if next == 0 { 0.0 } else { last as f64 };
            let sign = if next == 0 { -1.0 } else { 1.0 };
            let step = (self.time(edge + sign) - self.time(edge)).abs().max(1e-6);
            return edge + (time - self.time(edge)) / step;
        }
        let (a, b) = (self.beats[next - 1], self.beats[next]);
        (next - 1) as f64 + (time - a) / (b - a)
    }

    /// Seconds from one beat to the next around a time, over a good many of them.
    pub fn pace(&self, time: f64) -> f64 {
        let last = self.beats.len() - 1;
        let middle = self.beat(time).clamp(0.0, last as f64) as usize;
        let from = middle.saturating_sub(16).min(last.saturating_sub(32));
        let to = (from + 32).min(last);
        (self.beats[to] - self.beats[from]) / (to - from) as f64
    }

    /// The bar line closest to a time.
    pub fn bar_near(&self, time: f64) -> f64 {
        let first = self.first as f64;
        first + ((self.beat(time) - first) / BAR as f64).round() * BAR as f64
    }

    /// The first bar line that is not before a time.
    pub fn bar_after(&self, time: f64) -> f64 {
        let first = self.first as f64;
        // A hair before still counts.
        first + ((self.beat(time) - 0.12 - first) / BAR as f64).ceil() * BAR as f64
    }

    pub fn section(&self, time: f64) -> Option<&Section> {
        self.sections
            .iter()
            .find(|section| time >= section.from - 0.05 && time < section.to - 0.05)
    }

    /// How well something new could begin at a bar line, 0 to 3. Music goes in groups of four, eight
    /// and sixteen bars, counted from where its parts begin.
    pub fn phrase(&self, beat: f64) -> f32 {
        let time = self.time(beat);
        let Some(section) = self.section(time) else {
            return 0.0;
        };
        match (beat - self.beat(section.from)).round() as i64 {
            0 => 3.0,
            n if n % 32 == 0 => 2.0,
            n if n % 16 == 0 => 1.0,
            _ => 0.0,
        }
    }

    /// Where the part begins that everybody waits for, among those that begin in a stretch.
    pub fn best(&self, from: f64, to: f64) -> Option<f64> {
        let inside = |section: &&Section| section.from >= from - 0.05 && section.from < to;
        let peaks = self.sections.iter().filter(inside);
        let is_peak = |section: &&Section| section.label == Label::Peak && section.energy > 0.5;
        let first = peaks.clone().find(is_peak);
        let best = first.or_else(|| peaks.max_by(|a, b| a.energy.total_cmp(&b.energy)));
        best.map(|section| self.bar_near(section.from))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{Media, PartOf, Track};

    pub fn song(bpm: f64, seconds: f64) -> Song {
        let beat = 60.0 / bpm;
        let first = 0.5;
        let bar = beat * 4.0;
        let section = |from: f64, to: f64, energy: f32, label: Label| Section {
            from: first + from * bar,
            to: first + to * bar,
            energy,
            voice: 0.5,
            label,
        };
        let bars = ((seconds - first) / bar).floor();
        Song {
            duration: seconds,
            bpm: bpm as f32,
            beats: (0..)
                .map(|n| first + f64::from(n) * beat)
                .take_while(|at| *at < seconds)
                .map(|at| at as f32)
                .collect(),
            sure: 0.9,
            loudness: -12.0,
            start: 0.0,
            end: seconds,
            sections: vec![
                section(0.0, 8.0, 0.4, Label::Intro),
                section(8.0, 16.0, 0.6, Label::Verse),
                section(16.0, 32.0, 1.0, Label::Peak),
                section(32.0, bars, 0.5, Label::Outro),
            ],
            ..Song::default()
        }
    }

    fn project(clips: Vec<Clip>) -> Project {
        let media = |id: &str, part: Option<u8>| Media {
            id: id.into(),
            part: part.map(|part| PartOf {
                song: "a".into(),
                part,
            }),
            ..Media::default()
        };
        Project {
            tracks: clips
                .into_iter()
                .map(|clip| Track {
                    clips: vec![clip],
                    ..Track::default()
                })
                .collect(),
            media: vec![media("a", None), media("v", Some(0)), media("d", Some(1))],
            ..Project::default()
        }
    }

    fn clip(media: &str, start: f64, from: f64, length: f64) -> Clip {
        Clip {
            id: format!("{media}{start}"),
            media: media.into(),
            start,
            from,
            length,
            ..Clip::default()
        }
    }

    #[test]
    fn parts_and_pieces_are_one_song() {
        let project = project(vec![
            clip("v", 10.0, 0.0, 20.0),
            clip("d", 10.0, 0.0, 20.0),
            clip("d", 30.0, 20.0, 5.0),
            // Somewhere else, and after something was cut out.
            clip("d", 40.0, 25.0, 5.0),
            clip("d", 60.0, 50.0, 5.0),
        ]);
        let run = Run::of(&project, "v10").unwrap();
        assert_eq!(run.ids, ["v10", "d10", "d30"]);
        assert_eq!((run.start, run.end, run.has_parts), (10.0, 35.0, true));
        assert_eq!(run.when(5.0), 15.0);
        assert_eq!(Run::of(&project, "d60").unwrap().ids, ["d60"]);
    }

    #[test]
    fn beats_follow_speed_and_direction() {
        let song = song(120.0, 100.0);
        let clip = Clip {
            speed: 2.0,
            ..clip("a", 7.0, 10.5, 20.0)
        };
        let run = Run::of(&project(vec![clip.clone()]), "a7").unwrap();
        let tune = run.tune(&song).unwrap();
        assert!((tune.time(20.0) - 7.0).abs() < 1e-6);
        assert!((tune.pace(12.0) - 0.25).abs() < 1e-6);
        assert!((tune.beat(tune.time(33.3)) - 33.3).abs() < 1e-6);
        assert!((tune.beat(tune.time(-5.5)) + 5.5).abs() < 1e-6);

        let back = Clip {
            reverse: true,
            ..clip
        };
        let run = Run::of(&project(vec![back]), "a7").unwrap();
        let tune = run.tune(&song).unwrap();
        // The moment at 50.5 s is heard first, and it opens a bar.
        assert!((run.moment(7.0) - 50.5).abs() < 1e-9);
        assert!((tune.time(tune.bar_near(7.0)) - 7.0).abs() < 1e-5);
        assert!(tune.beats.windows(2).all(|pair| pair[1] > pair[0]));
    }
}
