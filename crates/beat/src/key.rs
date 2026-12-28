//! Which songs sound good together.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// 0 is C, 11 is B.
    pub tonic: u8,
    pub minor: bool,
}

impl Key {
    /// Place on the wheel that DJs use, from 1 to 12. Neighbours share all but one note.
    pub fn wheel(self) -> u8 {
        let major = if self.minor {
            self.tonic + 3
        } else {
            self.tonic
        } % 12;
        // C major is 8, and a fifth up is one further.
        (major * 7 + 7) % 12 + 1
    }

    pub fn shifted(self, semitones: i32) -> Self {
        Self {
            tonic: (i32::from(self.tonic) + semitones).rem_euclid(12) as u8,
            ..self
        }
    }

    /// 0 is a perfect match. Up to 1 is fine, more is a clash.
    pub fn distance(self, other: Self) -> f32 {
        let gap = i32::from(self.wheel()) - i32::from(other.wheel());
        let steps = gap.rem_euclid(12).min((-gap).rem_euclid(12));
        match (steps, self.minor == other.minor) {
            (0, true) => 0.0,
            (0, false) => 0.4,
            (1, true) => 0.5,
            (1, false) => 1.0,
            (2, true) => 1.6,
            (steps, _) => 1.5 + steps as f32 * 0.5,
        }
    }

    pub fn fits(self, other: Self) -> bool {
        self.distance(other) <= 1.0
    }

    /// The smallest change of pitch that makes this one fit the other.
    pub fn shift_to(self, other: Self) -> i32 {
        let cost = |by: &i32| self.shifted(*by).distance(other) + by.abs() as f32 * 0.35;
        let options = [0, 1, -1, 2, -2, 3, -3];
        let best = options
            .into_iter()
            .min_by(|a, b| cost(a).total_cmp(&cost(b)));
        best.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn key(tonic: u8, minor: bool) -> Key {
        Key { tonic, minor }
    }

    #[test]
    fn the_wheel_is_the_usual_one() {
        // A minor and C major 8, E minor 9, D minor 7, B major 1, F sharp minor 11.
        let wheel = [
            key(9, true),
            key(0, false),
            key(4, true),
            key(2, true),
            key(11, false),
            key(6, true),
        ];
        assert_eq!(wheel.map(Key::wheel), [8, 8, 9, 7, 1, 11]);
    }

    #[test]
    fn shifts_are_small_and_only_when_needed() {
        assert_eq!(key(9, true).shift_to(key(4, true)), 0);
        assert_eq!(key(9, true).shift_to(key(10, true)), 1);
        for a in 0..12 {
            for b in 0..12 {
                let by = key(a, true).shift_to(key(b, false));
                assert!(by.abs() <= 3 && key(a, true).shifted(by).fits(key(b, false)));
            }
        }
    }
}
