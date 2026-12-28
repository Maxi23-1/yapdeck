//! Beats and seconds of a mashup, whose tempo may change where a new section begins.

/// One stretch in which the tempo stays the same.
#[derive(Clone, Copy, Debug)]
struct Step {
    beat: f64,
    time: f64,
    /// Seconds.
    length: f64,
}

#[derive(Clone, Debug)]
pub struct Pulse(Vec<Step>);

impl Pulse {
    /// From the beats at which a tempo begins, and the tempo.
    pub fn new(tempo: &[(f64, f64)]) -> Self {
        let mut steps: Vec<Step> = Vec::with_capacity(tempo.len().max(1));
        for (beat, bpm) in tempo {
            let time = steps
                .last()
                .map_or(0.0, |last| last.time + (beat - last.beat) * last.length);
            steps.push(Step {
                beat: if steps.is_empty() { 0.0 } else { *beat },
                time,
                length: 60.0 / bpm,
            });
        }
        if steps.is_empty() {
            steps.push(Step {
                beat: 0.0,
                time: 0.0,
                length: 0.5,
            });
        }
        Self(steps)
    }

    fn at(&self, is_past: impl Fn(&Step) -> bool) -> &Step {
        &self.0[self.0.partition_point(is_past).max(1) - 1]
    }

    /// Seconds from the start. The first tempo goes on before it, and the last one after the end.
    pub fn time(&self, beat: f64) -> f64 {
        let step = self.at(|step| step.beat <= beat);
        step.time + (beat - step.beat) * step.length
    }

    pub fn beat(&self, time: f64) -> f64 {
        let step = self.at(|step| step.time <= time);
        step.beat + (time - step.time) / step.length
    }

    /// Seconds that a beat lasts there.
    pub fn length(&self, beat: f64) -> f64 {
        self.at(|step| step.beat <= beat).length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tempo_may_change() {
        let pulse = Pulse::new(&[(0.0, 120.0), (8.0, 60.0), (12.0, 180.0)]);
        for (beat, time) in [
            (-2.0, -1.0),
            (4.0, 2.0),
            (8.0, 4.0),
            (10.0, 6.0),
            (15.0, 9.0),
        ] {
            assert!((pulse.time(beat) - time).abs() < 1e-9);
            assert!((pulse.beat(time) - beat).abs() < 1e-9);
        }
        assert_eq!((pulse.length(7.9), pulse.length(8.0)), (0.5, 1.0));
    }
}
