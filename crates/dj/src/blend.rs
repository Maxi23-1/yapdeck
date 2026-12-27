//! The ways from one song into the next. Each is a picture of the whole mixer for every moment
//! between 0, where only the old song plays, and 1, where only the new one does.

use crate::tape::PARTS;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Both together for a while. The bass changes hands in the middle.
    Smooth,
    /// The old one gets thinner while the new one opens up.
    Filter,
    /// The old singer goes on over the new music, and then the new singer takes over.
    Singer,
    /// The old one ends in an echo.
    Echo,
    /// Tension, a moment of silence, and the best part of the new one.
    Riser,
    /// The old record is stopped by hand.
    Brake,
    /// The old record is thrown back.
    Spin,
    /// From one beat to the next.
    Cut,
    /// Slowly, for songs that have no beat in common.
    Fade,
}

pub const STYLES: [Style; 9] = [
    Style::Smooth,
    Style::Filter,
    Style::Singer,
    Style::Echo,
    Style::Riser,
    Style::Brake,
    Style::Spin,
    Style::Cut,
    Style::Fade,
];

/// Controls of one deck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub bands: [f32; 3],
    pub sweep: f32,
    pub parts: [f32; PARTS],
}

impl Side {
    pub const PLAIN: Self = Self {
        bands: [1.0; 3],
        sweep: 0.0,
        parts: [1.0; PARTS],
    };
}

/// The mixer at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    /// 0 is all old song, 1 all new.
    pub fader: f32,
    pub old: Side,
    pub new: Side,
    pub echo: bool,
    /// Loudness of the rising noise.
    pub noise: f32,
    /// The last bar of the old song in shorter and shorter pieces, in beats.
    pub roll: Option<f64>,
    pub brake: bool,
    pub spin: bool,
}

/// Goes from 0 to 1 between two moments.
fn way(at: f32, from: f32, to: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Style {
    /// Beats from start to end.
    pub fn beats(self) -> f64 {
        match self {
            Self::Smooth | Self::Singer => 32.0,
            Self::Filter | Self::Riser => 16.0,
            Self::Fade => 16.0,
            Self::Echo => 8.0,
            Self::Brake | Self::Spin | Self::Cut => 4.0,
        }
    }

    /// Whether both songs play together, which needs beats and tempos that fit.
    pub fn overlaps(self) -> bool {
        matches!(self, Self::Smooth | Self::Filter | Self::Singer)
    }

    /// When the new song starts to play, from 0 to 1.
    pub fn entry(self) -> f64 {
        if self.overlaps() || self == Self::Fade {
            0.0
        } else {
            1.0
        }
    }

    /// The mixer at `at`, from 0 to 1. `beats` is the length of the whole way.
    pub fn picture(self, at: f64, beats: f64) -> Picture {
        let left = (1.0 - at) * beats;
        let at = at as f32;
        let mut now = Picture {
            fader: 0.0,
            old: Side::PLAIN,
            new: Side::PLAIN,
            echo: false,
            noise: 0.0,
            roll: None,
            brake: false,
            spin: false,
        };
        // The bass changes hands within one beat.
        let swap = way(at, 0.5 - 0.5 / beats as f32, 0.5 + 0.5 / beats as f32);
        match self {
            Self::Smooth => {
                now.fader = 0.5 * way(at, 0.0, 0.3) + 0.5 * way(at, 0.68, 1.0);
                now.old.bands = [
                    1.0 - swap,
                    mix(1.0, 0.75, way(at, 0.5, 0.8)),
                    mix(1.0, 0.35, way(at, 0.45, 0.85)),
                ];
                now.new.bands = [
                    swap,
                    mix(0.75, 1.0, way(at, 0.2, 0.5)),
                    mix(0.5, 1.0, way(at, 0.0, 0.4)),
                ];
            }
            Self::Filter => {
                now.fader = 0.5 * way(at, 0.0, 0.35) + 0.5 * way(at, 0.55, 1.0);
                now.old.sweep = 0.72 * way(at, 0.05, 0.95);
                now.old.bands[0] = 1.0 - swap;
                now.new.sweep = -0.62 * (1.0 - way(at, 0.0, 0.62));
                now.new.bands[0] = swap;
            }
            Self::Singer => {
                now.fader = 0.5 * way(at, 0.0, 0.2) + 0.5 * way(at, 0.8, 1.0);
                let music = 1.0 - way(at, 0.12, 0.38);
                let voice = 1.0 - way(at, 0.6, 0.72);
                now.old.parts = [voice, music, 1.0 - way(at, 0.24, 0.27), music];
                let entry = way(at, 0.0, 0.25);
                now.new.parts = [way(at, 0.64, 0.76), entry, way(at, 0.24, 0.27), entry];
            }
            Self::Echo => {
                now.echo = left < 3.0;
                now.old.sweep = 0.3 * way(at, 0.3, 0.95);
                now.fader = if at >= 1.0 { 1.0 } else { 0.0 };
            }
            Self::Riser => {
                now.old.sweep = 0.7 * way(at, 0.0, 0.92);
                now.old.bands[0] = 1.0 - way(at, 0.0, 0.5);
                now.noise = way(at, 0.0, 0.93);
                now.roll = match left {
                    l if l > 8.0 => None,
                    l if l > 4.0 => Some(1.0),
                    l if l > 2.0 => Some(0.5),
                    _ => Some(0.25),
                };
                // Nothing at all for a moment, so that what follows hits harder.
                if left < 1.0 {
                    now.noise = 0.0;
                    now.old.bands = [0.0; 3];
                }
                now.fader = if at >= 1.0 { 1.0 } else { 0.0 };
            }
            Self::Brake | Self::Spin => {
                now.brake = self == Self::Brake && left < 2.5;
                now.spin = self == Self::Spin && left < 2.0;
                now.fader = if at >= 1.0 { 1.0 } else { 0.0 };
            }
            Self::Cut => now.fader = if at >= 1.0 { 1.0 } else { 0.0 },
            Self::Fade => now.fader = way(at, 0.0, 1.0),
        }
        now
    }
}

/// What is known about two songs when a way between them is chosen.
#[derive(Clone, Copy, Debug)]
pub struct Match {
    /// Both have a beat that was found with some certainty.
    pub sure: bool,
    /// How much faster or slower the new one has to play, 0.05 is five percent.
    pub strain: f64,
    pub keys_fit: bool,
    /// The parts of both can be told apart.
    pub split: bool,
    /// The old one is sung at the end, the new one at the start.
    pub sung: [bool; 2],
    /// The new one has a part worth waiting for.
    pub has_drop: bool,
}

/// Picks a way that will sound good. `turn` makes sure that it is not always the same.
pub fn choose(songs: Match, last: Option<Style>, turn: u32) -> Style {
    let hard = [
        Style::Echo,
        Style::Brake,
        Style::Spin,
        Style::Echo,
        Style::Cut,
    ];
    let options: &[Style] = if !songs.sure {
        &[Style::Fade, Style::Echo]
    } else if songs.strain.abs() > 0.1 {
        &hard
    } else if !songs.keys_fit {
        &[Style::Filter, Style::Echo, Style::Filter, Style::Riser]
    } else if songs.split && songs.sung[0] {
        &[Style::Singer, Style::Smooth]
    } else if songs.sung[0] && songs.sung[1] {
        &[Style::Filter, Style::Echo, Style::Filter]
    } else if songs.has_drop {
        &[Style::Smooth, Style::Riser, Style::Filter, Style::Smooth]
    } else {
        &[Style::Smooth, Style::Filter, Style::Smooth]
    };
    let count = options.len() as u32;
    let pick = |turn: u32| options[(turn % count) as usize];
    let first = pick(turn);
    if Some(first) != last {
        return first;
    }
    (1..count)
        .map(|by| pick(turn + by))
        .find(|style| Some(*style) != last)
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_starts_with_the_old_song_and_ends_with_the_new() {
        for style in STYLES {
            let start = style.picture(0.0, style.beats());
            assert_eq!(start.fader, 0.0, "{style:?}");
            assert_eq!(start.old, Side::PLAIN, "{style:?}");
            assert!(!start.echo && !start.brake && !start.spin && start.roll.is_none());
            let end = style.picture(1.0, style.beats());
            assert_eq!(end.fader, 1.0, "{style:?}");
            assert_eq!(end.new, Side::PLAIN, "{style:?}");
            assert_eq!(end.noise, 0.0, "{style:?}");
        }
    }

    #[test]
    fn there_is_never_more_than_one_bass() {
        for style in STYLES.into_iter().filter(|style| style.overlaps()) {
            for step in 0..=100 {
                let now = style.picture(f64::from(step) / 100.0, style.beats());
                let bass = |side: Side| side.bands[0] * side.parts[2];
                let both = bass(now.old) + bass(now.new);
                assert!((0.9..1.15).contains(&both), "{style:?} {step}: {both}");
            }
        }
    }

    #[test]
    fn songs_that_do_not_fit_never_overlap() {
        let mut last = None;
        for turn in 0..20 {
            let songs = Match {
                sure: true,
                strain: 0.2,
                keys_fit: true,
                split: true,
                sung: [true; 2],
                has_drop: true,
            };
            let style = choose(songs, last, turn);
            assert!(!style.overlaps());
            assert_ne!(Some(style), last);
            last = Some(style);
        }
    }
}
