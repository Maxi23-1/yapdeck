//! Where the beats of a song are. Everything the decks do in time goes through here.

use std::sync::Arc;

/// Beats in a bar.
pub const BAR: f64 = 4.0;

/// The beats of a song, in seconds. Before the first and after the last one the tempo goes on.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    beats: Arc<[f64]>,
    /// Beat that opens the first whole bar.
    downbeat: usize,
    bpm: f64,
}

impl Grid {
    /// Without beats, or with a tempo that makes no sense, everything counts at 120.
    pub fn new(beats: &[f32], downbeat: usize, bpm: f32) -> Self {
        let bpm = f64::from(bpm);
        let bpm = if (30.0..=400.0).contains(&bpm) {
            bpm
        } else {
            120.0
        };
        let mut rising: Vec<f64> = Vec::with_capacity(beats.len());
        for &beat in beats {
            let beat = f64::from(beat);
            if beat.is_finite() && rising.last().is_none_or(|last| beat > last + 0.05) {
                rising.push(beat);
            }
        }
        if rising.is_empty() {
            rising.push(0.0);
        }
        Self {
            downbeat: downbeat.min(rising.len() - 1),
            beats: rising.into(),
            bpm,
        }
    }

    pub fn bpm(&self) -> f64 {
        self.bpm
    }

    pub fn is_empty(&self) -> bool {
        self.beats.len() < 2
    }

    fn period(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Which beat is heard at a moment, counted from the first downbeat. 2.5 is half way between the
    /// third and the fourth beat of the first bar.
    pub fn beat_at(&self, seconds: f64) -> f64 {
        let next = self.beats.partition_point(|beat| *beat <= seconds);
        let beat = if next == 0 {
            (seconds - self.beats[0]) / self.period()
        } else if next == self.beats.len() {
            (next - 1) as f64 + (seconds - self.beats[next - 1]) / self.period()
        } else {
            let (from, to) = (self.beats[next - 1], self.beats[next]);
            (next - 1) as f64 + (seconds - from) / (to - from)
        };
        beat - self.downbeat as f64
    }

    /// The moment of a beat, whole or not.
    pub fn time_of(&self, beat: f64) -> f64 {
        let beat = beat + self.downbeat as f64;
        let last = self.beats.len() - 1;
        if beat < 0.0 {
            return self.beats[0] + beat * self.period();
        }
        let index = beat as usize;
        if index >= last {
            return self.beats[last] + (beat - last as f64) * self.period();
        }
        let (from, to) = (self.beats[index], self.beats[index + 1]);
        from + (to - from) * (beat - index as f64)
    }

    /// Beats in a second around a moment, evened out over two bars so that a drummer who breathes
    /// does not make the other deck wobble.
    pub fn pace_at(&self, seconds: f64) -> f64 {
        let beat = self.beat_at(seconds).round();
        let (from, to) = (self.time_of(beat - BAR), self.time_of(beat + BAR));
        2.0 * BAR / (to - from)
    }

    /// The closest multiple of `step` beats.
    pub fn snap(&self, seconds: f64, step: f64) -> f64 {
        self.time_of((self.beat_at(seconds) / step).round() * step)
    }

    /// The same songs with the beats somewhere else, for a grid that was found a bit off.
    pub fn shifted(&self, seconds: f64) -> Self {
        Self {
            beats: self.beats.iter().map(|beat| beat + seconds).collect(),
            ..self.clone()
        }
    }

    /// The bars start on another beat.
    pub fn turned(&self, beats: usize) -> Self {
        Self {
            downbeat: (self.downbeat + beats) % BAR as usize,
            ..self.clone()
        }
    }

    /// Twice as many beats, or half of them.
    pub fn at_pace(&self, twice: bool) -> Self {
        if twice {
            let mut beats = Vec::with_capacity(self.beats.len() * 2);
            for pair in self.beats.windows(2) {
                beats.extend([pair[0], (pair[0] + pair[1]) / 2.0]);
            }
            beats.extend(self.beats.last());
            return Self {
                beats: beats.into(),
                downbeat: self.downbeat * 2,
                bpm: self.bpm * 2.0,
            };
        }
        let odd = self.downbeat % 2;
        Self {
            beats: self.beats.iter().skip(odd).step_by(2).copied().collect(),
            downbeat: self.downbeat / 2,
            bpm: self.bpm / 2.0,
        }
    }

    pub fn beats(&self) -> &[f64] {
        &self.beats
    }

    pub fn downbeat(&self) -> usize {
        self.downbeat
    }
}

/// How many beats of one song go with a beat of the other, so that neither has to be stretched much.
pub fn fold(own: f64, other: f64) -> f64 {
    [1.0, 2.0, 0.5]
        .into_iter()
        .min_by(|a, b| {
            let strain = |fold: f64| (other * fold / own).ln().abs();
            strain(*a).total_cmp(&strain(*b))
        })
        .unwrap_or(1.0)
}

/// Brings a difference in beats into -0.5 to 0.5.
pub fn wrap(beats: f64) -> f64 {
    beats - beats.round()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady(bpm: f32, first: f32, count: usize) -> Grid {
        let beats: Vec<f32> = (0..count).map(|n| first + n as f32 * 60.0 / bpm).collect();
        Grid::new(&beats, 1, bpm)
    }

    #[test]
    fn beats_and_moments_are_each_others_inverse() {
        let grid = steady(120.0, 0.25, 40);
        for beat in [-7.3, -1.0, 0.0, 0.5, 12.25, 38.0, 60.5] {
            assert!((grid.beat_at(grid.time_of(beat)) - beat).abs() < 1e-4);
        }
        // The second beat opens the first bar.
        assert!((grid.time_of(0.0) - 0.75).abs() < 1e-6);
        assert!((grid.pace_at(5.0) - 2.0).abs() < 1e-4);
        assert!((grid.snap(3.1, 1.0) - 3.25).abs() < 1e-5);
        assert!((grid.snap(3.3, 4.0) - 2.75).abs() < 1e-5);
    }

    #[test]
    fn odd_grids_are_survived() {
        let grid = Grid::new(&[], 9, 0.0);
        assert_eq!(grid.bpm(), 120.0);
        assert!((grid.beat_at(1.0) - 2.0).abs() < 1e-9);
        let grid = Grid::new(&[1.0, 0.5, f32::NAN, 1.5], 0, 120.0);
        assert_eq!(grid.beats(), [1.0, 1.5]);
    }

    #[test]
    fn half_and_double_tempo_go_together() {
        assert_eq!(fold(174.0, 86.0), 2.0);
        assert_eq!(fold(70.0, 142.0), 0.5);
        assert_eq!(fold(120.0, 128.0), 1.0);
        let grid = steady(80.0, 0.0, 20);
        let twice = grid.at_pace(true);
        assert_eq!(twice.bpm(), 160.0);
        assert!((twice.time_of(0.0) - grid.time_of(0.0)).abs() < 1e-6);
        assert!((twice.at_pace(false).time_of(3.0) - grid.time_of(3.0)).abs() < 1e-6);
    }
}
