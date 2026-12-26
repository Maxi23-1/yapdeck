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

/// Zero-latency limiter. Loud passages are turned down smoothly; whatever is too sudden for that
/// is rounded off by a soft curve that never passes the ceiling.
pub(crate) struct Limiter {
    ceiling: f32,
    level: Envelope,
}

impl Limiter {
    const KNEE: f32 = 0.8;
    /// Sustained peaks are brought down to here, into the gentle part of the curve.
    const TARGET: f32 = 0.9;

    pub fn new(sample_rate: f32, ceiling: f32) -> Self {
        Self { ceiling, level: Envelope::new(sample_rate, 0.0012, 0.09) }
    }

    pub fn reset(&mut self) {
        self.level.reset();
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let target = self.ceiling * Self::TARGET;
        let level = self.level.next(x);
        let y = if level > target { x * target / level } else { x };

        let knee = self.ceiling * Self::KNEE;
        let over = y.abs() - knee;
        if over <= 0.0 {
            return y;
        }
        let room = self.ceiling - knee;
        (knee + room * over / (room + over)).copysign(y)
    }

    pub fn process(&mut self, block: &mut [f32]) {
        for x in block {
            *x = self.next(*x);
        }
    }
}
