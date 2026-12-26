use std::f32::consts::{FRAC_1_SQRT_2, PI};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    LowPass,
    HighPass,
    Peak,
    LowShelf,
    HighShelf,
}

/// Second-order filter with a fixed response, built as a state-variable filter (Simper) because
/// its state survives sweeping the frequency or gain without bumps.
#[derive(Clone, Copy)]
pub(crate) struct Filter {
    a: [f32; 3],
    /// How much of the input, band and low signals make up the output.
    mix: [f32; 3],
    z: [f32; 2],
}

impl Default for Filter {
    fn default() -> Self {
        Self { a: [0.0; 3], mix: [1.0, 0.0, 0.0], z: [0.0; 2] }
    }
}

impl Filter {
    /// Q values that turn two cascaded low- or high-passes into a fourth-order Butterworth.
    pub const BUTTERWORTH_4: [f32; 2] = [0.541_196_1, 1.306_563];
    pub const BUTTERWORTH_2: f32 = FRAC_1_SQRT_2;

    pub fn new(shape: Shape, sample_rate: f32, hz: f32, q: f32, gain_db: f32) -> Self {
        let mut filter = Self::default();
        filter.set(shape, sample_rate, hz, q, gain_db);
        filter
    }

    /// Changes the response and keeps the state. `gain_db` only matters to peaks and shelves.
    pub fn set(&mut self, shape: Shape, sample_rate: f32, hz: f32, q: f32, gain_db: f32) {
        let g = (PI * hz.clamp(1.0, sample_rate * 0.49) / sample_rate).tan();
        let k = 1.0 / q;
        let amp = 10f32.powf(gain_db / 40.0);
        let (g, k, mix) = match shape {
            Shape::LowPass => (g, k, [0.0, 0.0, 1.0]),
            Shape::HighPass => (g, k, [1.0, -k, -1.0]),
            Shape::Peak => (g, k / amp, [1.0, k / amp * (amp * amp - 1.0), 0.0]),
            Shape::LowShelf => (g / amp.sqrt(), k, [1.0, k * (amp - 1.0), amp * amp - 1.0]),
            Shape::HighShelf => {
                (g * amp.sqrt(), k, [amp * amp, k * (1.0 - amp) * amp, 1.0 - amp * amp])
            }
        };
        let a = 1.0 / (1.0 + g * (g + k));
        self.a = [a, g * a, g * g * a];
        self.mix = mix;
    }

    /// Lets everything through.
    pub fn bypass(&mut self) {
        self.mix = [1.0, 0.0, 0.0];
    }

    pub fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let v = x - self.z[1];
        let band = self.a[0] * self.z[0] + self.a[1] * v;
        let low = self.z[1] + self.a[1] * self.z[0] + self.a[2] * v;
        self.z = [2.0 * band - self.z[0], 2.0 * low - self.z[1]];
        self.mix[0] * x + self.mix[1] * band + self.mix[2] * low
    }
}

/// State-variable filter with all its outputs, for sweeping and resonating.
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
