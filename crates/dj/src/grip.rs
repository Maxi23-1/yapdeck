//! What moves a record instead of the motor: a hand, its own weight, or a brake.

use crate::{BLOCK, RATE};

const FRAMES: f64 = RATE as f64;
/// Seconds in a block.
const TICK: f64 = BLOCK as f64 / FRAMES;
/// Fastest a hand or a spin can move a record.
pub const FASTEST: f64 = 24.0;

/// Follows a hand that tells where it is only every now and then. It moves evenly from one place to
/// the next in the time the hand usually takes, so that slow and fast movements both sound like
/// one movement, and it never goes further than the hand did.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    /// Where the hand is, and where the record is on its way there, in frames of the song.
    wanted: f64,
    goal: f64,
    /// Frames of the song in a block.
    pace: f64,
    /// Blocks since the hand was last heard of, and how many it usually takes.
    since: f64,
    gap: f64,
    moved: bool,
}

impl Hand {
    /// How hard the record is pulled along. Critically damped, so it does not swing.
    const STIFF: f64 = 130.0;
    /// Longer than a hand usually takes, or the record would stop and go.
    const SLACK: f64 = 1.35;

    pub fn new(at: f64) -> Self {
        Self {
            wanted: at,
            goal: at,
            pace: 0.0,
            since: 0.0,
            gap: 6.0,
            moved: false,
        }
    }

    pub fn drag(&mut self, frames: f64) {
        self.wanted += frames;
        self.moved = true;
    }

    /// Speed at the end of the next block, for a record at `at` that has this speed now.
    fn step(&mut self, speed: f64, at: f64) -> f64 {
        self.since += 1.0;
        if std::mem::take(&mut self.moved) {
            // After a rest this says nothing about how often it comes.
            if (2.0..24.0).contains(&self.since) {
                self.gap += (self.since - self.gap) * 0.25;
            }
            self.pace = (self.wanted - self.goal) / (self.gap.max(2.0) * Self::SLACK);
            self.since = 0.0;
        }
        let left = self.wanted - self.goal;
        let step = if self.pace.abs() >= left.abs() {
            left
        } else {
            self.pace
        };
        self.goal += step;
        let missing = (self.goal - at) / FRAMES;
        let ahead = step / BLOCK as f64 - speed;
        let push = Self::STIFF * Self::STIFF * missing + 2.0 * Self::STIFF * ahead;
        (speed + push * TICK).clamp(-FASTEST, FASTEST)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Grip {
    Hand(Hand),
    /// Let go: friction brings it back to what the motor does. With `back` it then goes to where the
    /// song would have been.
    Sliding {
        back: bool,
    },
    /// Slows down until it stops.
    Brake {
        seconds: f64,
    },
    /// Thrown backwards, for so many seconds. `left` goes from 1 to 0 meanwhile.
    Spin {
        left: f64,
        seconds: f64,
    },
    /// The motor runs backwards.
    Back,
    /// To and fro in time with the song.
    Scratch {
        beat: f64,
        /// Beats in a second.
        pace: f64,
    },
    /// Comes up to speed from nothing.
    Start {
        seconds: f64,
    },
    /// The motor is too weak, or too strong.
    Dragging {
        share: f64,
    },
}

pub enum Move {
    Speed(f64),
    /// The motor has it again, back where the song would have been or not.
    Free {
        back: bool,
    },
    Stop,
}

impl Grip {
    pub fn step(&mut self, speed: f64, motor: f64, at: f64) -> Move {
        match self {
            Self::Hand(hand) => Move::Speed(hand.step(speed, at)),
            Self::Sliding { back } => {
                // A hand that rests lets the record go in a moment. One that was thrown takes longer.
                let gap = motor - speed;
                let change = (11.0 + 2.2 * gap.abs()) * TICK;
                if change >= gap.abs() {
                    return Move::Free { back: *back };
                }
                Move::Speed(speed + change.copysign(gap))
            }
            Self::Brake { seconds } => {
                if speed <= 0.0 {
                    return Move::Stop;
                }
                Move::Speed((speed - TICK / *seconds).max(0.0))
            }
            Self::Spin { left, seconds } => {
                *left -= TICK / *seconds;
                if *left <= 0.0 {
                    return Move::Stop;
                }
                let wanted = -7.5 * *left * *left;
                Move::Speed(speed + (wanted - speed) * 0.35)
            }
            Self::Back => Move::Speed(speed + (-motor - speed) * 0.3),
            Self::Scratch { beat, pace } => {
                *beat += *pace * TICK;
                Move::Speed(speed + (scratched(*beat) - speed) * 0.5)
            }
            Self::Start { seconds } => {
                let next = speed + motor * TICK / *seconds;
                if next >= motor {
                    return Move::Free { back: false };
                }
                Move::Speed(next)
            }
            Self::Dragging { share } => Move::Speed(speed + (motor * *share - speed) * 0.06),
        }
    }
}

/// Speed of a hand that scratches: one long move and two short ones in every beat. Each of them
/// ends where it began.
fn scratched(beat: f64) -> f64 {
    let inside = beat.rem_euclid(1.0);
    let moves = if inside < 0.5 { 2.0 } else { 4.0 };
    3.2 * (std::f64::consts::TAU * inside * moves).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Moves a record by hand, with news every `every` blocks, and returns its speeds.
    fn follow(every: usize, speed: f64, blocks: usize) -> (Vec<f64>, f64) {
        let mut hand = Hand::new(0.0);
        let (mut at, mut now) = (0.0, 0.0);
        let mut speeds = Vec::new();
        for block in 0..blocks {
            if block % every == 0 {
                hand.drag(speed * (every * BLOCK) as f64);
            }
            let next = hand.step(now, at);
            at += (now + next) / 2.0 * BLOCK as f64;
            now = next;
            speeds.push(now);
        }
        let moved = speed * (blocks.div_ceil(every) * every * BLOCK) as f64;
        (speeds, moved - at)
    }

    #[test]
    fn an_even_hand_gives_an_even_speed() {
        // News 125 and 60 times a second, and slowly, only 25 times.
        for every in [3, 6, 15] {
            for speed in [0.08, 1.0, -4.0] {
                let (speeds, behind) = follow(every, speed, 400);
                for now in &speeds[200..] {
                    assert!((now / speed - 1.0).abs() < 0.05, "{every} {speed}: {now}");
                }
                // The disc on the screen and the sound are not far apart.
                let late = (behind / speed).abs() / FRAMES;
                assert!(late < 0.012 + every as f64 * TICK * 1.4, "{every}: {late}");
            }
        }
    }

    #[test]
    fn a_hand_that_stops_stops_the_record() {
        let mut hand = Hand::new(0.0);
        let (mut at, mut now, mut furthest) = (0.0f64, 0.0, 0.0f64);
        for block in 0..200 {
            if block < 60 && block % 6 == 0 {
                hand.drag(3.0 * 6.0 * BLOCK as f64);
            }
            let next = hand.step(now, at);
            at += (now + next) / 2.0 * BLOCK as f64;
            now = next;
            furthest = furthest.max(at);
        }
        let place = 10.0 * 3.0 * 6.0 * BLOCK as f64;
        assert!((at - place).abs() < 5.0 && now.abs() < 1e-3, "{at} {place}");
        // Hardly any further than the hand.
        assert!(furthest - place < 700.0, "{}", furthest - place);
    }

    #[test]
    fn a_scratch_stays_where_it_is() {
        let mut grip = Grip::Scratch {
            beat: 0.0,
            pace: 2.0,
        };
        let (mut at, mut now) = (0.0f64, 0.0);
        let (mut slowest, mut fastest) = (0.0f64, 0.0f64);
        for _ in 0..(4.0 / TICK) as usize {
            if let Move::Speed(next) = grip.step(now, 1.0, 0.0) {
                at += (now + next) / 2.0 * TICK;
                now = next;
            }
            (slowest, fastest) = (slowest.min(now), fastest.max(now));
            assert!((-0.1..0.4).contains(&at), "{at}");
        }
        assert!(slowest < -2.0 && fastest > 2.0, "{slowest} {fastest}");
    }

    #[test]
    fn a_throw_spins_out() {
        let time = |speed: f64| {
            let (mut grip, mut now, mut blocks) = (Grip::Sliding { back: false }, speed, 0);
            while let Move::Speed(next) = grip.step(now, 1.0, 0.0) {
                (now, blocks) = (next, blocks + 1);
            }
            f64::from(blocks) * TICK
        };
        assert!((0.05..0.12).contains(&time(0.0)), "{}", time(0.0));
        assert!((0.3..0.7).contains(&time(8.0)), "{}", time(8.0));
        assert!((0.3..0.8).contains(&time(-8.0)), "{}", time(-8.0));
    }
}
