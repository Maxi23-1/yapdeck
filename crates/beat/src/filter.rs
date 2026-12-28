//! Small filters for a song that streams by.

use std::f32::consts::PI;

/// Second-order filter.
#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    const Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

    pub const fn raw(b: [f32; 3], a: [f32; 2]) -> Self {
        Self { b, a, z: [0.0; 2] }
    }

    pub fn low(rate: f32, hertz: f32) -> Self {
        let (cos, alpha, scale) = Self::angle(rate, hertz);
        let side = (1.0 - cos) / 2.0 * scale;
        Self::raw(
            [side, 2.0 * side, side],
            [-2.0 * cos * scale, (1.0 - alpha) * scale],
        )
    }

    pub fn high(rate: f32, hertz: f32) -> Self {
        let (cos, alpha, scale) = Self::angle(rate, hertz);
        let side = (1.0 + cos) / 2.0 * scale;
        Self::raw(
            [side, -2.0 * side, side],
            [-2.0 * cos * scale, (1.0 - alpha) * scale],
        )
    }

    fn angle(rate: f32, hertz: f32) -> (f32, f32, f32) {
        let (sin, cos) = (2.0 * PI * hertz / rate).sin_cos();
        let alpha = sin / (2.0 * Self::Q);
        (cos, alpha, 1.0 / (1.0 + alpha))
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The filter that loudness is measured through (BS.1770), at 48 kHz.
pub const fn ear() -> [Biquad; 2] {
    [
        Biquad::raw(
            [1.535_124_9, -2.691_696_2, 1.198_392_8],
            [-1.690_659_3, 0.732_480_8],
        ),
        Biquad::raw([1.0, -2.0, 1.0], [-1.990_047_5, 0.990_072_25]),
    ]
}

/// Splits a sound into low, middle and high frequencies.
pub struct Split {
    low: [Biquad; 2],
    rest: [Biquad; 2],
    middle: [Biquad; 2],
    high: [Biquad; 2],
}

impl Split {
    pub fn new(rate: f32, first: f32, second: f32) -> Self {
        Self {
            low: [Biquad::low(rate, first); 2],
            rest: [Biquad::high(rate, first); 2],
            middle: [Biquad::low(rate, second); 2],
            high: [Biquad::high(rate, second); 2],
        }
    }

    #[inline]
    pub fn next(&mut self, x: f32) -> [f32; 3] {
        let run = |pair: &mut [Biquad; 2], x| {
            let y = pair[0].next(x);
            pair[1].next(y)
        };
        let rest = run(&mut self.rest, x);
        [
            run(&mut self.low, x),
            run(&mut self.middle, rest),
            run(&mut self.high, rest),
        ]
    }
}

/// Halves the sample rate. Sample `n` that comes out is where sample `2 n` went in.
pub struct Halver {
    taps: [f32; Self::REACH],
    /// What went in and is still needed, apart in even and odd samples.
    even: Vec<f32>,
    odd: Vec<f32>,
}

impl Halver {
    const REACH: usize = 12;

    pub fn new() -> Self {
        let mut taps: [f32; Self::REACH] = std::array::from_fn(|k| {
            let t = (2 * k + 1) as f32;
            let place = PI * t / (2 * Self::REACH) as f32;
            let window = 0.42 + 0.5 * place.cos() + 0.08 * (2.0 * place).cos();
            (PI * t / 2.0).sin() / (PI * t) * window
        });
        let sum: f32 = taps.iter().sum();
        taps.iter_mut().for_each(|tap| *tap *= 0.25 / sum);
        Self {
            taps,
            even: vec![0.0; Self::REACH],
            odd: vec![0.0; Self::REACH],
        }
    }

    /// `input` has an even length. Everything comes out `REACH` samples late.
    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        for pair in input.as_chunks::<2>().0 {
            self.even.push(pair[0]);
            self.odd.push(pair[1]);
        }
        let count = self.even.len().saturating_sub(2 * Self::REACH);
        let first = out.len();
        out.extend(
            self.even[Self::REACH..Self::REACH + count]
                .iter()
                .map(|x| x * 0.5),
        );
        for (k, tap) in self.taps.iter().enumerate() {
            let after = &self.odd[Self::REACH + k..][..count];
            let before = &self.odd[Self::REACH - 1 - k..][..count];
            for ((y, a), b) in out[first..].iter_mut().zip(after).zip(before) {
                *y += (a + b) * tap;
            }
        }
        self.even.drain(..count);
        self.odd.drain(..count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_keeps_the_time_and_stops_what_would_fold() {
        let tone = |hertz: f32| -> Vec<f32> {
            (0..9600)
                .map(|n| (2.0 * PI * hertz * n as f32 / 48_000.0).sin())
                .collect()
        };
        for hertz in [440.0, 5000.0, 9000.0] {
            let (mut out, mut halver) = (Vec::new(), Halver::new());
            tone(hertz)
                .chunks(480)
                .for_each(|part| halver.push(part, &mut out));
            for (n, y) in out.iter().enumerate().skip(100) {
                let wanted = (2.0 * PI * hertz * n as f32 / 24_000.0).sin();
                assert!((y - wanted).abs() < 0.02, "{hertz} Hz");
            }
        }
        let mut out = Vec::new();
        Halver::new().push(&tone(16_000.0), &mut out);
        assert!(out[100..].iter().all(|y| y.abs() < 0.01));
    }

    #[test]
    fn the_three_bands_are_apart() {
        for (hertz, band) in [(50.0, 0), (700.0, 1), (9000.0, 2)] {
            let mut split = Split::new(48_000.0, 200.0, 2000.0);
            let mut peaks = [0.0f32; 3];
            for n in 0..48_000 {
                let parts = split.next((2.0 * PI * hertz * (n % 48_000) as f32 / 48_000.0).sin());
                if n > 24_000 {
                    peaks = std::array::from_fn(|k| peaks[k].max(parts[k].abs()));
                }
            }
            assert!(peaks[band] > 0.85, "{peaks:?}");
            assert!(
                (0..3).all(|other| other == band || peaks[other] < 0.05),
                "{peaks:?}"
            );
        }
    }
}
