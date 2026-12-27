//! Picks a way from one song into the next. What fits the songs comes first, then where the evening
//! is, and then what was not heard for a while.

use crate::blend::Style;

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
    /// The old one is sung where it is left, the new one where it comes in, and in its best part.
    pub sung: [bool; 3],
    /// The new one has a part worth waiting for, and the old one has one to go back to.
    pub drops: [bool; 2],
    /// How much stronger the new one is, from -1 to 1.
    pub rise: f32,
}

/// Where in an evening it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Calm,
    Warm,
    Big,
}

/// What was done so far, and what comes next in it.
#[derive(Clone, Debug, Default)]
pub struct Set {
    /// The latest is the first.
    last: [Option<Style>; 5],
    count: usize,
    seed: u32,
}

impl Set {
    /// Two songs to warm up, a big moment, some air, and so on, always a bit higher.
    const ARC: [Mood; 8] = [
        Mood::Warm,
        Mood::Big,
        Mood::Calm,
        Mood::Warm,
        Mood::Big,
        Mood::Big,
        Mood::Calm,
        Mood::Warm,
    ];

    pub fn remember(&mut self, style: Style) {
        self.last.rotate_right(1);
        self.last[0] = Some(style);
        self.count += 1;
    }

    fn mood(&self, rise: f32) -> Mood {
        match Self::ARC[self.count % Self::ARC.len()] {
            // A song that takes the energy away is no big moment, and one that brings a lot is.
            Mood::Big if rise < -0.25 => Mood::Warm,
            Mood::Calm if rise > 0.2 => Mood::Warm,
            mood => mood,
        }
    }

    pub fn choose(&mut self, songs: Match) -> Style {
        let mood = self.mood(songs.rise);
        self.seed = self.seed.wrapping_add(0x9e37_79b9);
        let score = |style: Style| {
            let again = self.last.iter().position(|last| *last == Some(style));
            let fresh = again.map_or(1.0, |ago| [0.0, 0.2, 0.45, 0.65, 0.8][ago]);
            let mut dice = self.seed ^ (style as u32 + 1).wrapping_mul(0x85eb_ca6b);
            dice = (dice ^ (dice >> 15)).wrapping_mul(0x2c1b_3c6d);
            dice ^= dice >> 13;
            let luck = 0.75 + 0.5 * (dice % 1024) as f32 / 1024.0;
            fit(style, songs) * suits(style, mood) * fresh * luck
        };
        crate::STYLES
            .into_iter()
            .max_by(|a, b| score(*a).total_cmp(&score(*b)))
            .unwrap_or(Style::Echo)
    }
}

/// How well a way goes with two songs. 0 is not at all.
fn fit(style: Style, songs: Match) -> f32 {
    let Match {
        sure,
        split,
        keys_fit,
        sung: [old_sings, new_sings, best_sings],
        drops: [new_drop, old_drop],
        ..
    } = songs;
    let together = sure && songs.strain.abs() <= 0.1;
    let when = |fits: bool, score: f32| if fits { score } else { 0.0 };
    if style.overlaps() && !together {
        return 0.0;
    }
    // Two singers at once are only avoided with the parts at hand.
    let clear = split || !(old_sings && new_sings);
    match style {
        Style::Smooth => when(keys_fit, if clear { 2.4 } else { 0.3 }),
        Style::Filter => {
            let voices = if clear { 1.9 } else { 0.8 };
            if keys_fit {
                voices
            } else {
                voices * 0.6
            }
        }
        Style::Singer => when(split && old_sings && keys_fit, 3.0),
        // Only drums meet before the big moment, so the keys do not matter.
        Style::Epic => when(new_drop, if split { 3.0 } else { 1.8 }),
        Style::DoubleDrop => {
            let clear = split || !(old_sings && best_sings);
            when(keys_fit && new_drop && old_drop && clear, 2.6)
        }
        Style::Acapella => when(split && old_sings, 2.5),
        Style::Drums => when(keys_fit, if split { 2.3 } else { 1.2 }),
        Style::Chop => when(new_drop, if keys_fit { 1.5 } else { 2.0 }),
        Style::Loop => when(keys_fit && clear, 1.7),
        Style::Riser => when(sure && new_drop, if together { 1.9 } else { 2.5 }),
        Style::Echo => {
            if together {
                0.9
            } else {
                1.7
            }
        }
        Style::Wash => {
            if together {
                0.9
            } else {
                1.8
            }
        }
        Style::Tape => when(sure, if together { 0.8 } else { 1.7 }),
        Style::Brake => when(sure, if together { 0.7 } else { 1.5 }),
        Style::Spin => when(sure, if together { 0.6 } else { 1.3 }),
        Style::Cut => when(sure, if together { 0.3 } else { 0.8 }),
        Style::Fade => {
            if sure {
                0.1
            } else {
                2.4
            }
        }
    }
}

fn suits(style: Style, mood: Mood) -> f32 {
    let (calm, warm, big) = match style {
        Style::Smooth | Style::Singer => (1.5, 1.0, 0.4),
        Style::Filter | Style::Fade | Style::Wash | Style::Loop => (1.4, 1.0, 0.5),
        Style::Drums => (0.8, 1.3, 0.8),
        Style::Echo | Style::Tape => (1.0, 1.0, 0.7),
        Style::Acapella => (0.7, 1.0, 1.3),
        Style::Epic | Style::DoubleDrop => (0.15, 0.6, 1.9),
        Style::Riser | Style::Chop => (0.3, 0.9, 1.5),
        Style::Brake | Style::Spin | Style::Cut => (0.5, 1.0, 1.0),
    };
    match mood {
        Mood::Calm => calm,
        Mood::Warm => warm,
        Mood::Big => big,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const GOOD: Match = Match {
        sure: true,
        strain: 0.02,
        keys_fit: true,
        split: true,
        sung: [true, false, true],
        drops: [true; 2],
        rise: 0.0,
    };

    fn set(songs: Match, count: usize) -> Vec<Style> {
        let mut set = Set::default();
        let mut styles = Vec::new();
        for _ in 0..count {
            let style = set.choose(songs);
            set.remember(style);
            styles.push(style);
        }
        styles
    }

    #[test]
    fn songs_that_do_not_fit_never_overlap() {
        let far = Match {
            strain: 0.2,
            ..GOOD
        };
        let unsure = Match {
            sure: false,
            ..GOOD
        };
        for style in set(far, 30).into_iter().chain(set(unsure, 30)) {
            assert!(!style.overlaps(), "{style:?}");
        }
    }

    #[test]
    fn a_set_is_never_the_same_trick_twice_in_a_row() {
        let whole = Match {
            split: false,
            ..GOOD
        };
        let clash = Match {
            keys_fit: false,
            ..GOOD
        };
        for songs in [GOOD, whole, clash] {
            let styles = set(songs, 24);
            assert!(styles.windows(2).all(|pair| pair[0] != pair[1]));
            let different: HashSet<_> = styles.iter().map(|style| *style as u32).collect();
            assert!(different.len() >= 6, "{styles:?}");
            // The big ones are heard, but they stay something special.
            let big = |style: &&Style| matches!(style, Style::Epic | Style::DoubleDrop);
            let count = styles.iter().filter(big).count();
            assert!((2..=12).contains(&count), "{styles:?}");
        }
    }

    #[test]
    fn without_the_parts_nothing_that_needs_them_is_chosen() {
        let whole = Match {
            split: false,
            ..GOOD
        };
        let needs = |style: &Style| matches!(style, Style::Singer | Style::Acapella);
        assert!(!set(whole, 40).iter().any(|style| needs(style)));
        assert!(set(GOOD, 40).iter().any(needs));
    }
}
