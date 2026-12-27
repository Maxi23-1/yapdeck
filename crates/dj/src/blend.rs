//! The ways from one song into the next. Each is a picture of the whole mixer for every moment
//! between 0, where only the old song plays, and 1, where only the new one does.
//!
//! The moments are written in beats of the usual length of a way, so that what changes does so on
//! a bar line, and the new song arrives on the first beat of a phrase.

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
    /// The big one: the old voice echoes away, the drums change hands, everything rises, a breath of
    /// silence, and then the best part of the new song.
    Epic,
    /// The best parts of both land together.
    DoubleDrop,
    /// Only the old voice is left, and then the new song comes in with all it has.
    Acapella,
    /// First the drums of the new song, then all of it.
    Drums,
    /// Both take turns, faster and faster.
    Chop,
    /// A loop of the old song gets shorter and melts into the new one.
    Loop,
    /// The old song drowns in reverb.
    Wash,
    /// The old one runs down like a tape machine while the new one starts up.
    Tape,
}

pub const STYLES: [Style; 17] = [
    Style::Smooth,
    Style::Filter,
    Style::Singer,
    Style::Echo,
    Style::Riser,
    Style::Brake,
    Style::Spin,
    Style::Cut,
    Style::Fade,
    Style::Epic,
    Style::DoubleDrop,
    Style::Acapella,
    Style::Drums,
    Style::Chop,
    Style::Loop,
    Style::Wash,
    Style::Tape,
];

/// Controls of one deck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hands {
    pub bands: [f32; 3],
    pub sweep: f32,
    pub parts: [f32; PARTS],
    /// On top of the fader. The echo hears what is left, and the reverb too.
    pub gain: f32,
    /// What is heard directly.
    pub dry: f32,
    /// How much goes into the echo and into the reverb.
    pub echo: f32,
    pub wash: f32,
}

impl Hands {
    pub const PLAIN: Self = Self {
        bands: [1.0; 3],
        sweep: 0.0,
        parts: [1.0; PARTS],
        gain: 1.0,
        dry: 1.0,
        echo: 0.0,
        wash: 0.0,
    };
}

/// The mixer at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    /// 0 is all old song, 1 all new.
    pub fader: f32,
    pub old: Hands,
    pub new: Hands,
    /// How far the noise has risen, and how much of a tone rises with it.
    pub noise: f32,
    pub tone: f32,
    /// Strokes of a snare in a beat, 0 for none, and how loud.
    pub snare: (u32, f32),
    /// The old song in shorter and shorter pieces, in beats.
    pub roll: Option<f64>,
    pub brake: bool,
    pub spin: bool,
}

/// What hits when the new song arrives: how hard, how deep, and seconds of falling noise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    pub level: f32,
    pub deep: f32,
    pub fall: f64,
}

/// What a way has to know about the two songs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stage {
    /// The parts of both can be told apart.
    pub split: bool,
    /// Somebody sings in the old one. If not, its melody takes the place of the voice.
    pub old_sings: bool,
    /// The new one sings in its best part, so that the old one had better not.
    pub new_sings: bool,
    /// The new one has a bass when it should take over. If not, the old one keeps its own for
    /// longer.
    pub new_deep: bool,
}

/// Goes from 0 to 1 between two moments.
fn way(at: f32, from: f32, to: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Goes from 0 to 1 just before a beat, so that the beat itself is already the other way.
fn turn(at: f32, beat: f32) -> f32 {
    way(at, beat - 0.22, beat - 0.02)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// What both decks need on top of a fader in the middle when they play different parts, so that
/// together they are as loud as one song.
const SHARED: f32 = 1.3;

impl Style {
    /// Beats from start to end.
    pub fn beats(self) -> f64 {
        match self {
            Self::DoubleDrop => 40.0,
            Self::Smooth | Self::Singer | Self::Epic | Self::Drums => 32.0,
            Self::Filter | Self::Riser | Self::Fade | Self::Acapella | Self::Chop | Self::Loop => {
                16.0
            }
            Self::Echo | Self::Wash | Self::Tape => 8.0,
            Self::Brake | Self::Spin | Self::Cut => 4.0,
        }
    }

    /// Whether both songs play together, which needs beats and tempos that fit.
    pub fn overlaps(self) -> bool {
        matches!(
            self,
            Self::Smooth
                | Self::Filter
                | Self::Singer
                | Self::Epic
                | Self::DoubleDrop
                | Self::Drums
                | Self::Chop
                | Self::Loop
        )
    }

    /// When the new song starts to play, from 0 to 1.
    pub fn entry(self) -> f64 {
        match self {
            Self::DoubleDrop => 0.2,
            Self::Tape => 0.75,
            Self::Fade => 0.0,
            style if style.overlaps() => 0.0,
            _ => 1.0,
        }
    }

    /// When the bass changes hands if both have one, from 0 to 1.
    pub fn swaps(self) -> f64 {
        if self == Self::Singer {
            0.25
        } else {
            0.5
        }
    }

    /// When the new song goes to its best part once more, from 0 to 1. Until then it only lent some
    /// of it.
    pub fn lands(self) -> Option<f64> {
        match self {
            Self::Epic | Self::Chop => Some(1.0),
            Self::Drums => Some(0.5),
            _ => None,
        }
    }

    /// When the old song goes to its best part, from 0 to 1.
    pub fn old_lands(self) -> Option<f64> {
        (self == Self::DoubleDrop).then_some(0.2)
    }

    /// Whether it is about the best part of the new song, even if a long intro comes before it.
    pub fn is_showy(self) -> bool {
        matches!(
            self,
            Self::Riser
                | Self::Brake
                | Self::Spin
                | Self::Epic
                | Self::DoubleDrop
                | Self::Acapella
                | Self::Drums
                | Self::Chop
        )
    }

    /// What hits on the first beat of the new song.
    pub fn arrival(self) -> Option<Arrival> {
        let (level, deep, fall) = match self {
            Self::Epic => (1.0, 1.0, 3.5),
            Self::DoubleDrop => (1.0, 1.0, 3.0),
            Self::Riser => (0.9, 0.8, 2.5),
            Self::Acapella => (0.8, 0.8, 2.0),
            Self::Brake => (0.6, 0.6, 0.0),
            Self::Chop | Self::Wash => (0.55, 0.4, 1.5),
            Self::Spin | Self::Tape => (0.5, 0.5, 0.0),
            Self::Echo | Self::Loop | Self::Drums => (0.4, 0.2, 1.2),
            Self::Cut => (0.3, 0.0, 0.0),
            Self::Smooth | Self::Filter | Self::Singer | Self::Fade => return None,
        };
        Some(Arrival { level, deep, fall })
    }

    /// When that is, from 0 to 1.
    pub fn arrives(self) -> f64 {
        match self {
            Self::DoubleDrop => 0.2,
            Self::Drums | Self::Loop => 0.5,
            _ => 1.0,
        }
    }

    /// The mixer at `at`, from 0 to 1.
    pub fn picture(self, at: f64, stage: Stage) -> Picture {
        let whole = self.beats() as f32;
        // Beats of the usual length since it began, and until it is over.
        let u = at as f32 * whole;
        let left = whole - u;
        let split = stage.split;
        // Beat on which the bass changes hands.
        let handover = |beat: f32, late: f32| if stage.new_deep { beat } else { late };
        let mut now = Picture {
            fader: 0.0,
            old: Hands::PLAIN,
            new: Hands::PLAIN,
            noise: 0.0,
            tone: 0.0,
            snare: (0, 0.0),
            roll: None,
            brake: false,
            spin: false,
        };
        let (old, new) = (&mut now.old, &mut now.new);
        if at >= 1.0 {
            now.fader = 1.0;
            return now;
        }
        match self {
            Self::Smooth => {
                now.fader = 0.5 * way(u, 0.0, 10.0) + 0.5 * way(u, 22.0, 31.0);
                let swap = turn(u, handover(16.0, 28.0));
                old.bands = [
                    1.0 - swap,
                    mix(1.0, 0.75, way(u, 16.0, 26.0)),
                    mix(1.0, 0.35, way(u, 14.0, 27.0)),
                ];
                new.bands = [
                    swap,
                    mix(0.75, 1.0, way(u, 6.0, 16.0)),
                    mix(0.5, 1.0, way(u, 0.0, 12.0)),
                ];
                if split {
                    // Never two singers, and the last word of the old one rings on.
                    old.parts[0] = 1.0 - turn(u, 16.0);
                    new.parts[0] = turn(u, 16.0);
                    old.parts[1] = 1.0 - turn(u, handover(24.0, 28.0));
                }
                old.echo = 0.4 * way(u, 14.5, 15.0) * (1.0 - way(u, 15.6, 16.0))
                    + 0.5 * way(u, 26.0, 27.0) * (1.0 - way(u, 29.0, 31.0));
            }
            Self::Filter => {
                now.fader = 0.5 * way(u, 0.0, 5.6) + 0.5 * way(u, 8.8, 16.0);
                let swap = turn(u, handover(8.0, 12.0));
                old.sweep = 0.72 * way(u, handover(0.8, 10.0), 15.2);
                old.bands[0] = 1.0 - swap;
                old.echo = 0.45 * way(u, 11.0, 12.0) * (1.0 - way(u, 14.0, 16.0));
                new.sweep = -0.62 * (1.0 - way(u, 0.0, 9.9));
                new.bands[0] = swap;
                if split {
                    old.parts[0] = 1.0 - swap;
                    new.parts[0] = swap;
                }
            }
            Self::Singer => {
                now.fader = 0.5 * way(u, 0.0, 6.4) + 0.5 * way(u, 25.6, 31.0);
                let music = 1.0 - way(u, 4.0, 12.0);
                let voice = 1.0 - turn(u, 20.0);
                let swap = turn(u, handover(8.0, 24.0));
                let melody = if stage.old_sings { music } else { voice };
                old.parts = [voice, music, 1.0 - swap, melody];
                old.echo = 0.75 * way(u, 18.6, 19.0) * (1.0 - way(u, 20.0, 21.0));
                let entry = way(u, 0.0, 8.0);
                let joins = if stage.old_sings {
                    entry
                } else {
                    turn(u, 20.0)
                };
                new.parts = [turn(u, 22.0), entry, swap, joins];
            }
            Self::Echo => {
                old.sweep = 0.3 * way(u, 2.4, 7.6);
                old.bands[0] = 1.0 - 0.8 * turn(u, 4.0);
                old.echo = 0.85 * way(u, 4.8, 5.2);
                // The last half beat is left to the echo.
                old.dry = 1.0 - turn(u, 7.6);
            }
            Self::Riser => {
                old.sweep = 0.7 * way(u, 0.0, 14.7);
                old.bands[0] = 1.0 - way(u, 0.0, 8.0);
                now.noise = way(u, 0.0, 14.9);
                now.tone = way(u, 4.0, 10.0);
                now.roll = match left {
                    l if l > 8.0 => None,
                    l if l > 4.0 => Some(1.0),
                    l if l > 2.0 => Some(0.5),
                    _ => Some(0.25),
                };
                now.snare = roll_up(left, 8.0);
                old.echo = 0.35 * way(u, 14.3, 14.7) * (1.0 - way(u, 14.9, 15.0));
                // Nothing at all for a moment, so that what follows hits harder.
                breathe(left, &mut now);
            }
            Self::Brake => {
                now.brake = left < 2.5;
                old.echo = 0.3 * way(u, 2.0, 3.0);
            }
            Self::Spin => {
                now.spin = left < 2.0;
                old.echo = 0.5 * way(u, 2.4, 3.0);
            }
            Self::Cut => {
                // A gap that is as short as a breath makes room for the first beat.
                old.gain = 1.0 - turn(u, 3.98);
            }
            Self::Fade => {
                now.fader = way(u, 0.0, 16.0);
                let middle = handover(8.0, 13.0);
                let swap = way(u, middle - 1.5, middle + 1.5);
                old.bands[0] = 1.0 - swap;
                new.bands[0] = swap;
            }
            Self::Epic => {
                now.fader = 0.5 * way(u, 6.5, 8.0);
                let shared = way(u, 6.5, 8.0);
                old.gain = mix(1.0, SHARED, shared);
                new.gain = SHARED;
                // One beat without drums, the last word rings, and then they are those of the other.
                old.echo = 0.8 * way(u, 6.6, 7.0) * (1.0 - way(u, 7.9, 8.1))
                    + 0.5 * way(u, 30.0, 30.6) * (1.0 - way(u, 30.9, 31.0));
                let drums = turn(u, 8.0);
                let thin = turn(u, 24.0);
                if split {
                    let gap = 1.0 - turn(u, 7.0);
                    old.parts = [
                        1.0 - drums,
                        gap,
                        gap.max(drums) * (1.0 - turn(u, 16.0)),
                        1.0,
                    ];
                    new.parts = [0.0, drums, 0.0, 0.0];
                } else {
                    old.bands = [1.0 - turn(u, 7.0), 1.0, mix(1.0, 0.4, drums)];
                    new.bands = [drums, 0.0, drums * 0.9];
                }
                // For the last bars the kick is gone, and everybody waits for it.
                new.bands[0] *= 1.0 - thin;
                new.sweep = 0.22 * way(u, 24.0, 31.0);
                old.sweep = 0.48 * way(u, 16.0, 30.8);
                now.noise = way(u, 14.0, 30.9);
                now.tone = way(u, 16.0, 26.0);
                now.snare = roll_up(left, 8.0);
                now.roll = match left {
                    l if l > 4.0 => None,
                    l if l > 2.0 => Some(0.5),
                    _ => Some(0.25),
                };
                breathe(left, &mut now);
            }
            Self::DoubleDrop => {
                // Up to the drop, like any other.
                if u < 8.0 {
                    old.sweep = 0.5 * way(u, 0.0, 6.9);
                    old.bands[0] = 1.0 - way(u, 0.0, 4.0);
                    now.noise = way(u, 0.0, 6.9);
                    now.tone = way(u, 2.0, 6.0);
                    now.snare = roll_up(8.0 - u, 8.0);
                    now.roll = match 8.0 - u {
                        l if l > 4.0 => None,
                        l if l > 2.0 => Some(0.5),
                        _ => Some(0.25),
                    };
                    now.fader = 0.5 * way(u, 7.0, 7.5);
                    breathe(8.0 - u, &mut now);
                    return now;
                }
                now.fader = 0.5 + 0.5 * way(u, 33.0, 39.0);
                (old.gain, new.gain) = (SHARED, mix(SHARED, 1.0, way(u, 33.0, 39.0)));
                // They swap what they play, and swap back.
                let traded = turn(u, 24.0) * (1.0 - turn(u, 32.0));
                let own = 1.0 - traded;
                if split {
                    // One of them sings, and never both.
                    let sings = if stage.new_sings { 0.0 } else { 1.0 };
                    let last = 1.0 - turn(u, 32.0);
                    old.parts = [sings * last, traded, traded, mix(0.7, 1.0, traded)];
                    new.parts = [1.0 - sings * last, own, own, mix(1.0, 0.7, traded)];
                } else {
                    old.bands = [traded, mix(0.6, 1.0, traded), mix(0.6, 1.0, traded)];
                    new.bands = [own, mix(1.0, 0.6, traded), mix(1.0, 0.6, traded)];
                }
                old.sweep = 0.6 * way(u, 32.0, 40.0);
                old.echo = 0.4 * way(u, 34.0, 35.0) * (1.0 - way(u, 37.0, 39.0));
            }
            Self::Acapella => {
                let bare = turn(u, 4.0);
                let rest = way(u, 4.0, 7.5);
                if split {
                    let melody = if stage.old_sings { 1.0 - rest } else { 1.0 };
                    old.parts = [1.0, 1.0 - bare, 1.0 - bare, melody];
                } else {
                    old.bands = [1.0 - bare, 1.0, mix(1.0, 0.45, bare)];
                }
                // A voice alone is quieter than a song.
                old.gain = mix(1.0, 1.35, rest);
                old.wash = 0.4 * way(u, 5.0, 12.0);
                old.echo = 0.8 * way(u, 13.4, 14.0);
                old.dry = 1.0 - turn(u, 15.5);
                now.noise = 0.75 * way(u, 8.0, 15.4) * (1.0 - way(u, 15.5, 15.8));
                now.snare = match left {
                    l if l > 4.0 || l < 0.6 => (0, 0.0),
                    l if l > 2.0 => (1, 0.35),
                    _ => (2, 0.5),
                };
            }
            Self::Drums => {
                now.fader = 0.5 * way(u, 0.0, 4.0) + 0.5 * way(u, 20.0, 31.0);
                let shared = way(u, 0.0, 8.0) * (1.0 - way(u, 18.0, 28.0));
                (old.gain, new.gain) = (mix(1.0, SHARED, shared), mix(1.0, SHARED, shared));
                let kick = turn(u, 8.0);
                let all = turn(u, 16.0);
                if split {
                    old.parts = [
                        1.0 - turn(u, 15.0),
                        1.0 - kick,
                        1.0 - all,
                        1.0 - way(u, 16.0, 28.0),
                    ];
                    new.parts = [all, 1.0, all, all];
                    // At first only what is above the kick.
                    new.bands[0] = kick;
                } else {
                    old.bands = [
                        1.0 - all,
                        1.0 - way(u, 15.0, 28.0),
                        1.0 - 0.8 * way(u, 4.0, 16.0),
                    ];
                    new.bands = [all, all, 1.0];
                }
                old.echo = 0.7 * way(u, 14.0, 14.6) * (1.0 - way(u, 15.8, 16.2));
                old.sweep = 0.5 * way(u, 16.0, 30.0);
                now.noise = 0.55 * way(u, 11.0, 15.9) * (1.0 - way(u, 15.9, 16.0));
            }
            Self::Chop => {
                const TURNS: [f32; 10] = [4.0, 8.0, 10.0, 12.0, 13.0, 14.0, 14.5, 15.0, 15.5, 16.0];
                let count = TURNS.iter().filter(|end| **end <= u).count();
                now.fader = if count % 2 == 1 { 1.0 } else { 0.0 };
                now.noise = 0.6 * way(u, 10.0, 15.8);
            }
            Self::Loop => {
                now.fader = 0.5 * way(u, 0.0, 6.0) + 0.5 * way(u, 9.0, 16.0);
                let swap = turn(u, handover(8.0, 12.0));
                old.bands[0] = 1.0 - swap;
                new.bands[0] = swap;
                new.sweep = -0.35 * (1.0 - way(u, 0.0, 7.5));
                if split {
                    old.parts[0] = 1.0 - turn(u, 12.0);
                    new.parts[0] = turn(u, 12.0);
                    old.parts[1] = 1.0 - turn(u, 8.0);
                }
                old.sweep = 0.62 * way(u, 6.0, 16.0);
                old.wash = 0.5 * way(u, 9.0, 14.0);
                now.roll = match left {
                    l if l >= 16.0 => None,
                    l if l > 8.0 => Some(4.0),
                    l if l > 4.0 => Some(2.0),
                    l if l > 2.0 => Some(1.0),
                    l if l > 1.0 => Some(0.5),
                    _ => Some(0.25),
                };
            }
            Self::Wash => {
                old.wash = 0.9 * way(u, 0.0, 4.0);
                old.dry = 1.0 - 0.85 * way(u, 2.0, 6.5);
                old.gain = mix(1.0, 1.15, way(u, 2.0, 6.0)) * (1.0 - turn(u, 7.6));
                old.bands[0] = 1.0 - way(u, 3.0, 5.0);
                old.sweep = -0.25 * way(u, 2.0, 7.0);
                now.noise = 0.5 * way(u, 3.0, 7.8);
            }
            Self::Tape => {
                now.brake = left < 4.0;
                now.fader = 0.5 * way(u, 5.8, 6.4) + 0.5 * way(u, 7.0, 7.9);
                new.gain = mix(SHARED, 1.0, way(u, 7.0, 7.9));
                old.sweep = -0.3 * way(u, 4.0, 8.0);
                old.bands[0] = 1.0 - turn(u, 6.0);
            }
        }
        now
    }

    /// Beats that the old record takes to stop.
    pub fn stops_in(self) -> f64 {
        if self == Self::Tape {
            4.0
        } else {
            2.2
        }
    }
}

/// Silence for the last beat before the big moment.
fn breathe(left: f32, now: &mut Picture) {
    if left > 1.0 || left <= 0.0 {
        return;
    }
    now.noise = 0.0;
    now.snare = (0, 0.0);
    now.old.gain = 0.0;
    now.new.gain = 0.0;
}

/// A snare that gets faster and louder over the last beats.
fn roll_up(left: f32, beats: f32) -> (u32, f32) {
    let way = 1.0 - left / beats;
    let rate = match left {
        l if l > beats => return (0, 0.0),
        l if l > beats * 0.5 => 1,
        l if l > beats * 0.25 => 2,
        _ => 4,
    };
    (rate, 0.25 + 0.4 * way)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stages() -> impl Iterator<Item = Stage> {
        (0..16).map(|n| Stage {
            split: n & 1 != 0,
            old_sings: n & 2 != 0,
            new_sings: n & 4 != 0,
            new_deep: n & 8 != 0,
        })
    }

    /// Every sixteenth of a beat.
    fn moments(style: Style) -> impl Iterator<Item = f64> {
        let steps = style.beats() as usize * 16;
        (0..=steps).map(move |step| step as f64 / steps as f64)
    }

    /// Share of each deck behind a fader that keeps the power the same.
    fn shares(now: &Picture) -> [f32; 2] {
        let angle = now.fader * std::f32::consts::FRAC_PI_2;
        [
            angle.cos() * now.old.gain * now.old.dry,
            angle.sin() * now.new.gain,
        ]
    }

    #[test]
    fn every_way_starts_with_the_old_song_and_ends_with_the_new() {
        for style in STYLES {
            for stage in stages() {
                let start = style.picture(0.0, stage);
                assert_eq!(start.fader, 0.0, "{style:?}");
                assert_eq!(start.old, Hands::PLAIN, "{style:?}");
                assert!(!start.brake && !start.spin && start.roll.is_none());
                let end = style.picture(1.0, stage);
                assert_eq!(end.fader, 1.0, "{style:?}");
                assert_eq!(end.new.parts, [1.0; PARTS], "{style:?}");
                assert_eq!(end.new.bands[1..], [1.0; 2], "{style:?}");
                assert_eq!(end.noise, 0.0, "{style:?}");
                assert_eq!(end.snare.0, 0, "{style:?}");
            }
        }
    }

    #[test]
    fn there_is_never_more_than_one_bass_or_one_singer() {
        for style in STYLES {
            for stage in stages() {
                for at in moments(style).filter(|at| *at >= style.entry()) {
                    let now = style.picture(at, stage);
                    let playing = shares(&now);
                    let sides = [now.old, now.new];
                    let heard = |part: usize, band: usize| {
                        let level =
                            |n: usize| playing[n] * sides[n].bands[band] * sides[n].parts[part];
                        (level(0), level(1))
                    };
                    // Both at once only for as long as it takes to hand it over.
                    let (a, b) = heard(2, 0);
                    assert!(
                        a.min(b) < 0.55 && a + b < 1.5,
                        "{style:?} {at}: bass {a} {b}"
                    );
                    if stage.split && style.overlaps() {
                        let (a, b) = heard(0, 1);
                        assert!(a.min(b) < 0.56, "{style:?} {at}: voice {a} {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn bass_changes_hands_within_a_beat() {
        for style in STYLES {
            for stage in stages() {
                let steps = moments(style).filter(|at| *at >= style.entry());
                let both = steps.filter(|at| {
                    let now = style.picture(*at, stage);
                    let playing = shares(&now);
                    let bass = |n: usize, side: Hands| playing[n] * side.bands[0] * side.parts[2];
                    bass(0, now.old).min(bass(1, now.new)) > 0.12
                });
                let beats = both.count() as f64 / 16.0;
                // One without a common beat has more time.
                let most = if style == Style::Fade { 3.0 } else { 0.5 };
                assert!(beats <= most, "{style:?}: {beats} beats with two of them");
            }
        }
    }

    #[test]
    fn what_plays_together_never_leaves_a_hole() {
        for style in STYLES.into_iter().filter(|style| style.overlaps()) {
            for stage in stages() {
                let mut empty = 0;
                for at in moments(style) {
                    let now = style.picture(at, stage);
                    let playing = shares(&now);
                    let sides = [now.old, now.new];
                    // Strength of a song in which all parts and bands are equal.
                    let level = |n: usize| {
                        let side = &sides[n];
                        let is_on = n == 0 || at >= style.entry();
                        let parts = side.parts.iter().map(|x| x * x).sum::<f32>() / 4.0;
                        let bands = side.bands.iter().map(|x| x * x).sum::<f32>() / 3.0;
                        if is_on {
                            playing[n] * playing[n] * parts * bands
                        } else {
                            0.0
                        }
                    };
                    let power = level(0) + level(1);
                    empty = if power < 0.12 { empty + 1 } else { 0 };
                    assert!(empty <= 17, "{style:?} {at}: too quiet for over a beat");
                }
            }
        }
    }
}
