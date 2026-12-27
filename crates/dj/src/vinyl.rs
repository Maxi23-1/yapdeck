//! Plays a song like a record: at any speed, in both directions, with the pitch following along.

use crate::{
    tape::{Loop, Tape},
    Frame, BLOCK,
};
use std::{f64::consts::PI, sync::OnceLock};

const TAPS: usize = 24;
const PHASES: usize = 256;
/// Share of the spectrum that is kept, for faster and faster playback. Without this, a record that
/// is spun fast would fold its highs down into noise.
const BANDS: [f64; 7] = [1.0, 0.84, 0.7, 0.5, 0.35, 0.25, 0.12];

/// From a tenth of its speed on, a record is as loud as it gets.
const FULL_AT: f64 = 10.0;

struct Kernels(Vec<Box<[f32]>>);

fn kernels() -> &'static Kernels {
    static KERNELS: OnceLock<Kernels> = OnceLock::new();
    KERNELS.get_or_init(|| Kernels(BANDS.iter().map(|band| kernel(*band)).collect()))
}

/// `PHASES + 1` rows of `TAPS` weights. The first row leaves frames as they are.
fn kernel(band: f64) -> Box<[f32]> {
    let centre = TAPS as f64 / 2.0;
    let mut table = Vec::with_capacity((PHASES + 1) * TAPS);
    for phase in 0..=PHASES {
        let offset = phase as f64 / PHASES as f64;
        let row = (0..TAPS).map(|tap| {
            let x = tap as f64 + 1.0 - centre - offset;
            let sinc = if x.abs() < 1e-9 {
                band
            } else {
                (PI * x * band).sin() / (PI * x)
            };
            let w = (x / centre).clamp(-1.0, 1.0);
            sinc * (0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos())
        });
        let row: Vec<f64> = row.collect();
        let total: f64 = row.iter().sum();
        table.extend(row.iter().map(|weight| (weight / total) as f32));
    }
    table.into_boxed_slice()
}

/// Frames of the song behind one block at the highest speed.
const WINDOW: usize = 24 * BLOCK + 2 * TAPS + 8;

pub struct Vinyl {
    window: Vec<Frame>,
}

impl Default for Vinyl {
    fn default() -> Self {
        // Worked out now, as there is no time for it once it plays.
        kernels();
        Self {
            window: Vec::with_capacity(WINDOW),
        }
    }
}

impl Vinyl {
    /// Fills `out` from position `at` on, while the speed goes from `first` to `last`. Returns the
    /// position after it.
    pub fn render(
        &mut self,
        tape: &mut Tape,
        at: f64,
        first: f64,
        last: f64,
        looped: Option<Loop>,
        out: &mut [Frame],
    ) -> f64 {
        const HALF: i64 = TAPS as i64 / 2;
        let count = out.len();
        let step = (last - first) / count as f64;
        // The speed changes evenly, so the turning point, if any, is where it is zero.
        let place = |n: f64| at + first * n + step * n * (n - 1.0) / 2.0;
        let end = place(count as f64);
        let turn = (first * last < 0.0).then(|| place(-first / step));
        let low = turn.unwrap_or(at).min(at).min(end).floor() as i64 - HALF;
        let high = turn.unwrap_or(at).max(at).max(end).floor() as i64 + HALF + 1;
        self.window.resize((high - low) as usize + 2, [0.0; 2]);
        tape.read(low, &mut self.window, looped);

        let speed = first.abs().max(last.abs());
        let band = BANDS.iter().position(|band| band * speed <= 1.001);
        let kernel = &kernels().0[band.unwrap_or(BANDS.len() - 1)];
        for (n, frame) in out.iter_mut().enumerate() {
            let position = place(n as f64) - low as f64;
            let index = position.floor();
            let phase = (position - index) * PHASES as f64;
            let row = (phase as usize).min(PHASES - 1);
            let blend = (phase - row as f64) as f32;
            let start = index as usize + 1 - HALF as usize;
            let window = &self.window[start..start + TAPS];
            let low = &kernel[row * TAPS..][..TAPS];
            let high = &kernel[(row + 1) * TAPS..][..TAPS];
            let mut sum = [0.0f32; 2];
            for ((from, low), high) in window.iter().zip(low).zip(high) {
                let weight = low + (high - low) * blend;
                sum[0] += from[0] * weight;
                sum[1] += from[1] * weight;
            }
            // A needle only hears what moves, so a record that stops falls silent.
            let moving = ((first + step * n as f64).abs() * FULL_AT) as f32;
            *frame = sum.map(|sample| sample * moving.min(1.0));
        }
        match looped {
            Some(looped) if last > 0.0 => looped.wrap(end),
            _ => end,
        }
    }
}
