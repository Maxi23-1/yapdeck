use super::analysis::{Analysis, Mark};

const GRAINS: usize = 24;
/// Longest fade-in of a grain; it covers the opening phase before the pulse.
const RISE_S: f32 = 0.005;

/// What to do with one voiced epoch.
#[derive(Clone, Copy)]
pub(crate) struct Grain {
    /// Distance to the next grain, in samples.
    pub period: f32,
    /// Playback speed of the grain, which scales its formants.
    pub formant: f32,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    active: bool,
    /// When the pulse is heard, in input samples.
    start: f64,
    /// Where the pulse is in the input.
    source: f64,
    speed: f32,
    rise: f32,
    length: f32,
    gain: f32,
    /// Fades keep the power of unrelated material constant instead of its amplitude.
    equal_power: bool,
}

/// Overlap-adds grains taken from an [`Analysis`].
pub(crate) struct Synthesis {
    sample_rate: f32,
    voices: [Voice; GRAINS],
    /// When the next pulse is due, in input samples.
    next: f64,
}

impl Synthesis {
    pub fn new(sample_rate: f32) -> Self {
        Self { sample_rate, voices: [Voice::default(); GRAINS], next: 0.0 }
    }

    pub fn reset(&mut self) {
        self.voices = [Voice::default(); GRAINS];
        self.next = 0.0;
    }

    /// Adds the resynthesised voice to `out`, which lines up with the block pushed last.
    /// `plan` decides pitch and formants for each voiced pulse; `unvoiced_formant` applies to
    /// everything else.
    pub fn render(
        &mut self,
        analysis: &Analysis,
        out: &mut [f32],
        unvoiced_formant: f32,
        mut plan: impl FnMut(&Mark) -> Grain,
    ) {
        let start = analysis.block_start(out.len());
        let end = (start + out.len() as i64) as f64;
        // A block reset or a long pause must not leave the schedule far behind.
        self.next = self.next.max(start as f64 - f64::from(2.0 * analysis.unvoiced_hop()));
        loop {
            let mark = analysis.nearest(self.next);
            let rise = self.rise(&mark);
            if self.next - f64::from(rise) >= end {
                break;
            }
            self.start_grain(analysis, &mark, rise, unvoiced_formant, &mut plan);
        }
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            voice.add(analysis, start, out);
        }
    }

    fn rise(&self, mark: &Mark) -> f32 {
        (0.5 * mark.period).min(RISE_S * self.sample_rate)
    }

    fn start_grain(
        &mut self,
        analysis: &Analysis,
        mark: &Mark,
        rise: f32,
        unvoiced_formant: f32,
        plan: &mut impl FnMut(&Mark) -> Grain,
    ) {
        let mut voice = Voice { active: true, start: self.next, rise, ..Voice::default() };
        if mark.voiced {
            let grain = plan(mark);
            voice.source = mark.time;
            voice.speed = grain.formant;
            voice.length = mark.period / grain.formant;
            // Pulses closer together or shorter carry a different power; undo both.
            voice.gain = (grain.period / mark.period * grain.formant).sqrt();
            self.next += f64::from(grain.period);
        } else {
            let hop = f64::from(analysis.unvoiced_hop());
            let length = analysis
                .voice_onset(self.next + 0.25 * hop, self.next + 1.6 * hop)
                .map_or(hop, |onset| onset - self.next);
            voice.source = self.next;
            voice.speed = unvoiced_formant;
            voice.length = length as f32;
            voice.gain = 1.0;
            voice.equal_power = (unvoiced_formant - 1.0).abs() > 0.01;
            self.next += length;
        }
        let slot = self.voices.iter().position(|v| !v.active).unwrap_or(0);
        self.voices[slot] = voice;
    }
}

impl Voice {
    fn add(&mut self, analysis: &Analysis, block_start: i64, out: &mut [f32]) {
        let offset = (block_start as f64 - self.start) as f32;
        let fall = self.rise.min(self.length);
        for (i, y) in out.iter_mut().enumerate() {
            let t = offset + i as f32;
            if t <= -self.rise || t >= self.length {
                continue;
            }
            let fade_in = smooth((t + self.rise) / self.rise);
            let fade_out = smooth((self.length - t) / fall);
            let mut window = fade_in * fade_out;
            if self.equal_power {
                window = window.sqrt();
            }
            let source = self.source + f64::from(t) * f64::from(self.speed);
            *y += analysis.read(source) * window * self.gain;
        }
        self.active = offset + (out.len() as f32) < self.length;
    }
}

/// Smoothstep: its two directions add up to one, like a raised cosine.
#[inline]
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
