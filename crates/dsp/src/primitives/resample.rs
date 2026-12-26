use std::f32::consts::PI;

const HALF: usize = 16;
const PHASES: usize = 256;

/// Streaming windowed-sinc sample-rate converter.
pub(crate) struct StreamResampler {
    /// `PHASES + 1` kernels of `2 * HALF` taps.
    table: Vec<f32>,
    history: [f32; 2 * HALF],
    /// Input samples per output sample.
    step: f32,
    /// Position of the next output, in input samples past the centre of the history.
    position: f32,
}

impl StreamResampler {
    pub fn new(from: f32, to: f32) -> Self {
        let cutoff = (to / from).min(1.0) * 0.94;
        let mut table = Vec::with_capacity((PHASES + 1) * 2 * HALF);
        for phase in 0..=PHASES {
            let offset = phase as f32 / PHASES as f32;
            let kernel: Vec<f32> = (0..2 * HALF)
                .map(|i| {
                    let t = i as f32 - (HALF as f32 - 1.0) - offset;
                    let sinc =
                        if t.abs() < 1e-6 { cutoff } else { (PI * cutoff * t).sin() / (PI * t) };
                    let w = (t / HALF as f32).clamp(-1.0, 1.0);
                    sinc * (0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos())
                })
                .collect();
            let sum: f32 = kernel.iter().sum();
            table.extend(kernel.iter().map(|k| k / sum));
        }
        Self { table, history: [0.0; 2 * HALF], step: from / to, position: 0.0 }
    }

    /// Delay in input samples.
    pub const LATENCY: usize = HALF;

    pub fn reset(&mut self) {
        self.history = [0.0; 2 * HALF];
        self.position = 0.0;
    }

    /// Takes one input sample and emits the outputs that became available.
    pub fn push(&mut self, x: f32, mut emit: impl FnMut(f32)) {
        self.history.rotate_left(1);
        self.history[2 * HALF - 1] = x;
        while self.position < 1.0 {
            let phase = self.position * PHASES as f32;
            let index = phase as usize;
            let t = phase - index as f32;
            let at = |i: usize| &self.table[i * 2 * HALF..(i + 1) * 2 * HALF];
            let mut sum = 0.0;
            for ((h, a), b) in self.history.iter().zip(at(index)).zip(at(index + 1)) {
                sum += h * (a + (b - a) * t);
            }
            emit(sum);
            self.position += self.step;
        }
        self.position -= 1.0;
    }
}
