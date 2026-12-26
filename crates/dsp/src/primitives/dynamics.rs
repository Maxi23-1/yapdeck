use super::time_coefficient;

/// Peak follower with separate attack and release.
#[derive(Clone, Copy, Default)]
pub(crate) struct Envelope {
    attack: f32,
    release: f32,
    pub level: f32,
}

impl Envelope {
    pub fn new(sample_rate: f32, attack_s: f32, release_s: f32) -> Self {
        let mut envelope = Self::default();
        envelope.set(sample_rate, attack_s, release_s);
        envelope
    }

    pub fn set(&mut self, sample_rate: f32, attack_s: f32, release_s: f32) {
        self.attack = time_coefficient(attack_s, sample_rate);
        self.release = time_coefficient(release_s, sample_rate);
    }

    pub fn reset(&mut self) {
        self.level = 0.0;
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let x = x.abs();
        let k = if x > self.level { self.attack } else { self.release };
        self.level += (x - self.level) * k;
        self.level
    }
}

/// Zero-latency limiter. Peaks between the knee and infinity land between the knee and the
/// ceiling, and the gain recovers slowly so that sustained loud passages are turned down rather
/// than clipped.
pub(crate) struct Limiter {
    ceiling: f32,
    release: f32,
    gain: f32,
}

impl Limiter {
    const KNEE: f32 = 0.8;

    pub fn new(sample_rate: f32, ceiling: f32) -> Self {
        Self { ceiling, release: time_coefficient(0.08, sample_rate), gain: 1.0 }
    }

    pub fn reset(&mut self) {
        self.gain = 1.0;
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let knee = self.ceiling * Self::KNEE;
        self.gain += (1.0 - self.gain) * self.release;
        let loud = x.abs() * self.gain;
        if loud > knee {
            let room = self.ceiling - knee;
            let over = loud - knee;
            let allowed = knee + room * over / (room + over);
            // Half of the correction is remembered; the rest is instantaneous.
            let y = allowed.copysign(x);
            self.gain *= 0.5 + 0.5 * allowed / loud;
            return y;
        }
        x * self.gain
    }

    pub fn process(&mut self, block: &mut [f32]) {
        for x in block {
            *x = self.next(*x);
        }
    }
}
