use super::tracker::{Tracker, MIN_HZ};
use crate::effects::CONTROL_BLOCK;
use crate::primitives::hermite;

/// Total delay of the voice path.
const LATENCY_S: f32 = 0.020;
/// How far behind the input epochs are placed; the pitch estimate describes about this moment.
const MARK_LAG_S: f32 = 0.009;
const UNVOICED_HOP_S: f32 = 0.006;
const MARKS: usize = 128;
/// Epochs may move this fraction of a period to reach a pulse.
const SEARCH: f32 = 0.18;
const PULL: f32 = 0.4;

/// One glottal pulse, or an evenly spaced placeholder in unvoiced sound.
#[derive(Clone, Copy)]
pub(crate) struct Mark {
    /// In input samples since the start.
    pub time: f64,
    pub period: f32,
    pub voiced: bool,
}

impl Mark {
    fn unvoiced(time: f64, hop: f32) -> Self {
        Self { time, period: hop, voiced: false }
    }
}

/// Recent input, its pitch and its epochs.
pub(crate) struct Analysis {
    latency: usize,
    mark_lag: f64,
    unvoiced_hop: f32,
    ring: Vec<f32>,
    /// Input samples received so far.
    now: i64,
    tracker: Tracker,
    marks: [Mark; MARKS],
    last_mark: usize,
    polarity: f32,
}

impl Analysis {
    pub fn new(sample_rate: f32) -> Self {
        let latency = (LATENCY_S * sample_rate).round() as usize;
        let reach = latency + (3.0 * sample_rate / MIN_HZ) as usize + 256;
        let unvoiced_hop = UNVOICED_HOP_S * sample_rate;
        Self {
            latency,
            mark_lag: f64::from(MARK_LAG_S * sample_rate),
            unvoiced_hop,
            ring: vec![0.0; reach.next_power_of_two()],
            now: 0,
            tracker: Tracker::new(sample_rate),
            marks: [Mark::unvoiced(0.0, unvoiced_hop); MARKS],
            last_mark: 0,
            polarity: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.now = 0;
        self.tracker.reset();
        self.marks = [Mark::unvoiced(0.0, self.unvoiced_hop); MARKS];
        self.last_mark = 0;
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    pub fn unvoiced_hop(&self) -> f32 {
        self.unvoiced_hop
    }

    pub fn push(&mut self, block: &[f32]) {
        let mask = self.ring.len() - 1;
        for &x in block {
            if self.at_tick() {
                self.place_marks();
            }
            self.ring[self.now as usize & mask] = x;
            self.now += 1;
            self.tracker.push(x);
        }
    }

    /// Whether a control block starts here. Decisions are only taken at these moments, which
    /// makes them independent of how blocks are sliced.
    fn at_tick(&self) -> bool {
        self.now % CONTROL_BLOCK as i64 == 0
    }

    /// The same question about the start of the block pushed last.
    pub fn block_starts_at_tick(&self, block: usize) -> bool {
        (self.now - block as i64) % CONTROL_BLOCK as i64 == 0
    }

    /// Input position that the first sample of the block pushed last corresponds to.
    pub fn block_start(&self, block: usize) -> i64 {
        self.now - (block + self.latency) as i64
    }

    /// The delayed input, untouched.
    pub fn dry(&self, position: i64) -> f32 {
        self.ring[position as usize & (self.ring.len() - 1)]
    }

    #[inline]
    pub fn read(&self, position: f64) -> f32 {
        let whole = position.floor();
        let t = (position - whole) as f32;
        let whole = whole as i64;
        if t == 0.0 {
            return self.dry(whole);
        }
        hermite(self.dry(whole - 1), self.dry(whole), self.dry(whole + 1), self.dry(whole + 2), t)
    }

    /// The epoch closest to `time`.
    pub fn nearest(&self, time: f64) -> Mark {
        let mut best = self.marks[self.last_mark];
        for back in 1..MARKS {
            let mark = self.marks[(self.last_mark + MARKS - back) % MARKS];
            if (mark.time - time).abs() >= (best.time - time).abs() {
                break;
            }
            best = mark;
        }
        best
    }

    /// The first voiced epoch after `from`, if it comes before `to` and starts a voiced stretch.
    pub fn voice_onset(&self, from: f64, to: f64) -> Option<f64> {
        let mut onset = None;
        for back in 0..MARKS {
            let mark = self.marks[(self.last_mark + MARKS - back) % MARKS];
            if mark.time <= from {
                break;
            }
            if mark.voiced && mark.time < to {
                onset = Some(mark.time);
            }
        }
        onset
    }

    fn place_marks(&mut self) {
        let horizon = self.now as f64 - self.mark_lag;
        loop {
            let last = self.marks[self.last_mark];
            let mark = if let Some(period) = self.tracker.period() {
                let (reach, pull) = if last.voiced {
                    (SEARCH * period, PULL)
                } else {
                    self.polarity = self.tracker.polarity();
                    (0.5 * period, 0.0)
                };
                let expected = last.time + f64::from(period);
                if expected + f64::from(reach) > horizon {
                    return;
                }
                let time = self.tracker.find_pulse(expected, reach, pull, self.polarity);
                Mark { time, period, voiced: true }
            } else {
                let time = last.time + f64::from(self.unvoiced_hop);
                if time > horizon {
                    return;
                }
                Mark::unvoiced(time, self.unvoiced_hop)
            };
            self.last_mark = (self.last_mark + 1) % MARKS;
            self.marks[self.last_mark] = mark;
        }
    }
}
