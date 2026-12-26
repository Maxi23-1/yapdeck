use std::f32::consts::{PI, SQRT_2};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    LowPass,
    HighPass,
    Peak,
    LowShelf,
    HighShelf,
}

/// Second-order filter (RBJ cookbook), transposed direct form II.
#[derive(Clone, Copy)]
pub(crate) struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b: [1.0, 0.0, 0.0], a: [0.0; 2], z: [0.0; 2] }
    }
}

impl Biquad {
    pub fn new(shape: Shape, sample_rate: f32, hz: f32, q: f32, gain_db: f32) -> Self {
        let mut filter = Self::default();
        filter.set(shape, sample_rate, hz, q, gain_db);
        filter
    }

    /// Changes the response and keeps the state, so it can be swept.
    pub fn set(&mut self, shape: Shape, sample_rate: f32, hz: f32, q: f32, gain_db: f32) {
        let w = 2.0 * PI * hz.clamp(1.0, sample_rate * 0.49) / sample_rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q.max(0.05));
        let amp = 10f32.powf(gain_db / 40.0);
        let shelf = 2.0 * amp.sqrt() * alpha;
        let (b, a) = match shape {
            Shape::LowPass => {
                let k = (1.0 - cos) / 2.0;
                ([k, 2.0 * k, k], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            Shape::HighPass => {
                let k = (1.0 + cos) / 2.0;
                ([k, -2.0 * k, k], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            Shape::Peak => (
                [1.0 + alpha * amp, -2.0 * cos, 1.0 - alpha * amp],
                [1.0 + alpha / amp, -2.0 * cos, 1.0 - alpha / amp],
            ),
            Shape::LowShelf => (
                [
                    amp * ((amp + 1.0) - (amp - 1.0) * cos + shelf),
                    2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos),
                    amp * ((amp + 1.0) - (amp - 1.0) * cos - shelf),
                ],
                [
                    (amp + 1.0) + (amp - 1.0) * cos + shelf,
                    -2.0 * ((amp - 1.0) + (amp + 1.0) * cos),
                    (amp + 1.0) + (amp - 1.0) * cos - shelf,
                ],
            ),
            Shape::HighShelf => (
                [
                    amp * ((amp + 1.0) + (amp - 1.0) * cos + shelf),
                    -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos),
                    amp * ((amp + 1.0) + (amp - 1.0) * cos - shelf),
                ],
                [
                    (amp + 1.0) - (amp - 1.0) * cos + shelf,
                    2.0 * ((amp - 1.0) - (amp + 1.0) * cos),
                    (amp + 1.0) - (amp - 1.0) * cos - shelf,
                ],
            ),
        };
        self.b = b.map(|v| v / a[0]);
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    /// Lets everything through and keeps the state, so the change is only a coefficient step.
    pub fn bypass(&mut self) {
        self.b = [1.0, 0.0, 0.0];
        self.a = [0.0; 2];
    }

    pub fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    /// Q values that turn two cascaded low- or high-passes into a fourth-order Butterworth.
    pub const BUTTERWORTH_4: [f32; 2] = [0.541_196_1, 1.306_563];
    pub const BUTTERWORTH_2: f32 = 1.0 / SQRT_2;
}

/// State-variable filter that stays stable under fast cutoff modulation.
#[derive(Clone, Copy, Default)]
pub(crate) struct Svf {
    g: f32,
    k: f32,
    a: f32,
    z: [f32; 2],
}

impl Svf {
    pub fn set(&mut self, sample_rate: f32, hz: f32, q: f32) {
        self.g = (PI * hz.clamp(10.0, sample_rate * 0.45) / sample_rate).tan();
        self.k = 1.0 / q;
        self.a = 1.0 / (1.0 + self.g * (self.g + self.k));
    }

    pub fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    /// Returns low-pass, band-pass (unity gain at the centre) and high-pass outputs.
    #[inline]
    pub fn next(&mut self, x: f32) -> (f32, f32, f32) {
        let high = (x - (self.g + self.k) * self.z[0] - self.z[1]) * self.a;
        let band = self.g * high + self.z[0];
        let low = self.g * band + self.z[1];
        self.z[0] = self.g * high + band;
        self.z[1] = self.g * band + low;
        (low, band * self.k, high)
    }
}

/// First-order low-pass.
#[derive(Clone, Copy, Default)]
pub(crate) struct OnePole {
    k: f32,
    y: f32,
}

impl OnePole {
    pub fn new(sample_rate: f32, hz: f32) -> Self {
        let mut filter = Self::default();
        filter.set(sample_rate, hz);
        filter
    }

    pub fn set(&mut self, sample_rate: f32, hz: f32) {
        self.k = 1.0 - (-2.0 * PI * hz.min(sample_rate * 0.49) / sample_rate).exp();
    }

    pub fn reset(&mut self) {
        self.y = 0.0;
    }

    #[inline]
    pub fn low(&mut self, x: f32) -> f32 {
        self.y += (x - self.y) * self.k;
        self.y
    }

    #[inline]
    pub fn high(&mut self, x: f32) -> f32 {
        x - self.low(x)
    }
}

pub(crate) struct DcBlock(OnePole);

impl DcBlock {
    pub fn new(sample_rate: f32) -> Self {
        Self(OnePole::new(sample_rate, 15.0))
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        self.0.high(x)
    }
}

/// First-order all-pass, the phaser's building block.
#[derive(Clone, Copy, Default)]
pub(crate) struct Allpass {
    z: f32,
}

impl Allpass {
    /// Coefficient that puts the 90° point at `hz`.
    pub fn coefficient(sample_rate: f32, hz: f32) -> f32 {
        let t = (PI * hz.clamp(10.0, sample_rate * 0.45) / sample_rate).tan();
        (t - 1.0) / (t + 1.0)
    }

    pub fn reset(&mut self) {
        self.z = 0.0;
    }

    #[inline]
    pub fn next(&mut self, x: f32, c: f32) -> f32 {
        let y = c * x + self.z;
        self.z = x - c * y;
        y
    }
}
