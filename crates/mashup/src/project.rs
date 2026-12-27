//! Opens a mashup in the sound editor: a track for every lane, cut where its sections begin.

use crate::{
    plan::{Plan, Stem},
    render::Rendered,
};
use yapdeck_studio::{Clip, Media, Project, Track};

/// Words for the names, which the app has in the language of the user.
pub struct Words<'a> {
    /// Voice, drums, bass, the rest, the whole song, and effects.
    pub parts: [&'a str; 6],
    /// Name of a kind of section.
    pub kind: &'a dyn Fn(crate::Kind) -> String,
}

/// Seconds of a fade at the outer edges of what a lane plays.
const FADE: f64 = 0.015;

pub fn project(plan: &Plan, rendered: &Rendered, words: &Words) -> Project {
    let mut project = Project {
        name: format!("{} x {}", plan.songs[0].title, plan.songs[1].title),
        volume: rendered.gain,
        ..Project::default()
    };
    let beat = plan.beat();
    for track in &rendered.tracks {
        let duration = track.pcm.duration();
        project.media.push(Media {
            id: track.name.clone(),
            name: track.name.clone(),
            ext: "pcm".into(),
            duration,
            ..Media::default()
        });
        let lane = track.lane.and_then(|n| plan.lanes.get(n));
        let part = match lane.map(|lane| lane.stem) {
            Some(Stem::Voice) => 0,
            Some(Stem::Drums) => 1,
            Some(Stem::Bass) => 2,
            Some(Stem::Rest) => 3,
            Some(Stem::Full) => 4,
            None => 5,
        };
        let name = match lane {
            Some(lane) => format!("{}: {}", words.parts[part], plan.songs[lane.song].title),
            None => words.parts[part].to_owned(),
        };
        // When it plays, in seconds. A voice rings on for a while in its room.
        let after = if lane.is_some_and(|lane| lane.lead) {
            1.2
        } else {
            0.0
        };
        let mut heard: Vec<(f64, f64)> = Vec::new();
        let spans: Vec<(f64, f64)> = match lane {
            Some(lane) => lane
                .clips
                .iter()
                .map(|clip| (clip.at * beat, (clip.at + clip.beats) * beat + after))
                .collect(),
            None => vec![(0.0, duration)],
        };
        for (from, to) in spans {
            match heard.last_mut() {
                Some(last) if from <= last.1 + 0.05 => last.1 = last.1.max(to),
                _ => heard.push((from, to)),
            }
        }
        let mut clips = Vec::new();
        for (from, to) in heard {
            let (from, to) = (from.max(0.0), to.min(duration));
            // Nobody wants to handle a sliver at a border.
            let near = |time: f64| time > from + 1.0 && time < to - 1.0;
            let mut cuts = vec![from];
            cuts.extend(
                plan.sections
                    .iter()
                    .map(|section| section.from)
                    .filter(|time| near(*time)),
            );
            cuts.push(to);
            for (n, pair) in cuts.windows(2).enumerate() {
                let middle = (pair[0] + pair[1]) / 2.0;
                let at = plan.sections.partition_point(|part| part.to <= middle);
                let section = plan.sections.get(at);
                let turned = rendered.moves.get(at).copied().unwrap_or(0.0);
                clips.push(Clip {
                    id: format!("{}-{}", track.name, clips.len()),
                    name: section.map_or_else(String::new, |section| (words.kind)(section.kind)),
                    media: track.name.clone(),
                    start: pair[0],
                    length: pair[1] - pair[0],
                    from: pair[0],
                    gain: 10f32.powf(turned / 20.0),
                    fade_in: if n == 0 && from > 0.0 { FADE } else { 0.0 },
                    fade_out: if n + 2 == cuts.len() { FADE } else { 0.0 },
                    ..Clip::default()
                });
            }
        }
        project.tracks.push(Track {
            id: track.name.clone(),
            name,
            // Both songs keep to their own side of the palette.
            color: lane.map_or(6, |lane| (lane.song * 3 + part.min(2)) as u8),
            clips,
            ..Track::default()
        });
    }
    project
}
