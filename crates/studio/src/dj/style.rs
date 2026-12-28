//! The ways from one song into the next, as lines over the beats that they take.

use super::edit::Moves;
use crate::Line;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Both together for a while. The bass changes hands in the middle.
    Smooth,
    /// Both at full strength, and on one beat the bass of the new one takes over.
    Bass,
    /// The old one gets thinner while the new one opens up.
    Filter,
    /// The old singer goes on over the new music.
    Singer,
    /// The old one ends in an echo.
    Echo,
    /// The old one drowns in a huge room.
    Wash,
    /// Tension, a breath of silence, and the new one hits.
    Riser,
    /// All of it: both build up together, and the best part of the new one lands.
    Epic,
    /// The old one slows down like a tape.
    Tape,
    /// From one beat to the next.
    Cut,
}

/// Beats of silence before something big.
const BREATH: f64 = 1.0;

/// The same before something that took `beats` beats to build up.
pub fn breath(beats: f64) -> f64 {
    if beats < 6.0 {
        BREATH / 2.0
    } else {
        BREATH
    }
}

/// Beats in which the bass changes hands.
const SWAP: f64 = 0.25;
/// Part of a beat in which something ends without a click.
const EDGE: f64 = 0.03;

fn line(points: &[(f64, f64)]) -> Line {
    points
        .iter()
        .map(|(at, value)| (*at, *value as f32))
        .collect()
}

impl Style {
    /// Usual length in beats.
    pub fn beats(self) -> f64 {
        match self {
            Self::Smooth | Self::Singer | Self::Epic => 32.0,
            Self::Bass | Self::Filter | Self::Riser => 16.0,
            Self::Echo | Self::Wash => 8.0,
            Self::Tape | Self::Cut => 4.0,
        }
    }

    /// Whether both songs are heard at once, which needs beats and tempos that fit.
    pub fn overlaps(self) -> bool {
        matches!(
            self,
            Self::Smooth | Self::Bass | Self::Filter | Self::Singer | Self::Epic
        )
    }

    /// Whether the new song comes in with its best part if nobody says otherwise.
    pub fn wants_best(self) -> bool {
        self == Self::Epic
    }

    /// How much has to be going on in the new song when it takes over, 0 to 1.
    pub fn lands_on(self) -> f32 {
        if matches!(self, Self::Riser | Self::Epic) {
            0.7
        } else {
            0.5
        }
    }

    /// What the old and the new song do in `beats` beats from the start of the way on.
    pub fn moves(self, beats: f64) -> (Moves, Moves) {
        let l = beats;
        let half = l / 2.0;
        let (mut old, mut new) = (Moves::default(), Moves::default());
        // On the beat itself the new bass is there.
        let swap = |at: f64| {
            (
                line(&[(at - SWAP, 1.0), (at - EDGE, 0.0)]),
                line(&[(at - SWAP, 0.0), (at - EDGE, 1.0)]),
            )
        };
        match self {
            Self::Smooth => {
                old.volume = line(&[(half, 1.0), (l * 0.8, 0.62), (l, 0.0)]);
                new.volume = line(&[(0.0, 0.0), (l * 0.12, 0.5), (l * 0.4, 0.88), (half, 1.0)]);
                (old.bass, new.bass) = swap(half);
                old.sweep = line(&[(half, 0.0), (l, 0.34)]);
                new.sweep = line(&[(0.0, 0.3), (l * 0.42, 0.0)]);
            }
            Self::Bass => {
                old.volume = line(&[(half, 1.0), (l * 0.75, 0.8), (l, 0.0)]);
                new.volume = line(&[(0.0, 0.0), (1.0, 0.7), (half, 1.0)]);
                (old.bass, new.bass) = swap(half);
            }
            Self::Filter => {
                old.volume = line(&[(l * 0.6, 1.0), (l * 0.85, 0.7), (l, 0.0)]);
                new.volume = line(&[(0.0, 0.0), (l * 0.15, 0.8), (half, 1.0)]);
                old.sweep = line(&[(0.0, 0.0), (half, 0.36), (l, 0.78)]);
                new.sweep = line(&[(0.0, -0.66), (half, -0.2), (l * 0.62, 0.0)]);
                (old.bass, new.bass) = swap(half);
            }
            Self::Singer => {
                let music = line(&[(l * 0.12, 1.0), (l * 0.4, 0.0)]);
                let (out, into) = swap(l * 0.25);
                old.parts = [
                    line(&[(l * 0.68, 1.0), (l * 0.75, 0.0)]),
                    music.clone(),
                    out,
                    music,
                ];
                new.volume = line(&[(0.0, 0.0), (l * 0.22, 0.9), (l * 0.4, 1.0)]);
                new.bass = into;
                // Two singers at once would only be noise.
                new.parts[0] = line(&[(l * 0.7, 0.0), (l * 0.76, 1.0)]);
            }
            Self::Echo => {
                // Thin only at the very end, so that the song does not leave before its echo.
                old.sweep = line(&[(half, 0.0), (l - 0.2, 0.36)]);
                old.bass = line(&[(l - 2.0, 1.0), (l - 0.5, 0.0)]);
            }
            Self::Wash => {
                old.sweep = line(&[(0.0, 0.0), (l - 0.2, 0.5)]);
                old.bass = line(&[(half, 1.0), (l - 1.0, 0.0)]);
                old.volume = line(&[(half, 1.0), (l, 0.8)]);
            }
            Self::Riser => {
                let end = l - breath(l);
                old.sweep = line(&[(0.0, 0.0), (end, 0.62)]);
                old.bass = line(&[(l * 0.25, 1.0), (half, 0.0)]);
                old.volume = line(&[(half, 1.0), (end - EDGE, 0.75), (end, 0.0)]);
            }
            Self::Epic => {
                let end = l - breath(l);
                old.volume = line(&[(half, 1.0), (end - EDGE, 0.6), (end, 0.0)]);
                old.bass = line(&[(half - 2.0, 1.0), (half, 0.0)]);
                old.sweep = line(&[(l * 0.25, 0.0), (half, 0.25), (end, 0.7)]);
                new.volume = line(&[
                    (0.0, 0.0),
                    (l * 0.3, 0.35),
                    (end - EDGE, 0.72),
                    (end, 0.0),
                    (l - EDGE, 0.0),
                    (l - EDGE / 3.0, 1.0),
                ]);
                new.bass = line(&[(l - EDGE, 0.0), (l - EDGE / 3.0, 1.0)]);
                new.sweep = line(&[
                    (0.0, 0.72),
                    (end, 0.4),
                    (l - EDGE, 0.4),
                    (l - EDGE / 3.0, 0.0),
                ]);
            }
            Self::Tape | Self::Cut => {}
        }
        (old, new)
    }
}

/// What is known about two songs when a way between them is chosen.
#[derive(Clone, Copy, Debug)]
pub struct Match {
    /// Both have a beat, and their tempos are close enough.
    pub in_time: bool,
    pub has_beat: bool,
    /// They are in keys that go together, or nobody knows.
    pub keys_fit: bool,
    /// The voice of the old one is apart, and somebody sings at its end.
    pub singer: bool,
    /// The new one has a part worth waiting for.
    pub has_best: bool,
}

/// Picks a way that will sound good. `turn` makes sure that it is not always the same.
pub fn choose(songs: Match, turn: usize) -> Style {
    let options: &[Style] = if !songs.has_beat {
        &[Style::Smooth, Style::Wash]
    } else if !songs.in_time {
        &[Style::Echo, Style::Riser, Style::Wash, Style::Tape]
    } else if !songs.keys_fit {
        &[Style::Echo, Style::Riser, Style::Filter]
    } else if songs.singer {
        &[Style::Singer, Style::Smooth, Style::Filter]
    } else if songs.has_best {
        &[Style::Smooth, Style::Filter, Style::Bass, Style::Riser]
    } else {
        &[Style::Smooth, Style::Bass, Style::Filter]
    };
    options[turn % options.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::line_at;

    const STYLES: [Style; 10] = [
        Style::Smooth,
        Style::Bass,
        Style::Filter,
        Style::Singer,
        Style::Echo,
        Style::Wash,
        Style::Riser,
        Style::Epic,
        Style::Tape,
        Style::Cut,
    ];

    #[test]
    fn every_way_starts_with_the_old_song_and_ends_with_the_new() {
        for style in STYLES {
            for beats in [4.0, 8.0, 16.0, 32.0] {
                let (old, new) = style.moves(beats);
                assert!(line_at(&old.volume, 0.0, 1.0) > 0.99, "{style:?}");
                assert!(line_at(&old.bass, 0.0, 1.0) > 0.99, "{style:?}");
                assert!(line_at(&old.sweep, 0.0, 0.0).abs() < 0.01, "{style:?}");
                for line in [&new.volume, &new.bass].into_iter().chain(&new.parts) {
                    assert_eq!(line_at(line, beats, 1.0), 1.0, "{style:?}");
                }
                assert_eq!(line_at(&new.sweep, beats, 0.0), 0.0, "{style:?}");
                if style.overlaps() && style != Style::Singer {
                    assert_eq!(line_at(&old.volume, beats, 1.0), 0.0, "{style:?}");
                }
                let lines = [&old.volume, &old.bass, &old.sweep, &new.volume, &new.bass];
                for line in lines.into_iter().chain([&new.sweep]) {
                    assert!(
                        line.windows(2).all(|pair| pair[0].0 < pair[1].0),
                        "{style:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn there_is_never_more_than_one_bass() {
        for style in STYLES.into_iter().filter(|style| style.overlaps()) {
            let (old, new) = style.moves(32.0);
            for step in 0..=3200 {
                let at = f64::from(step) / 100.0;
                let of = |moves: &Moves| {
                    line_at(&moves.volume, at, 1.0)
                        * line_at(&moves.bass, at, 1.0)
                        * line_at(&moves.parts[2], at, 1.0)
                };
                let (old, new) = (of(&old), of(&new));
                assert!(old + new < 1.1, "{style:?} at {at}: {old} and {new}");
            }
        }
    }
}
