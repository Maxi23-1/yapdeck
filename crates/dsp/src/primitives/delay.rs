use super::hermite;

/// Ring buffer read at a fractional distance behind the newest sample.
pub(crate) struct DelayLine {
    buffer: Vec<f32>,
    mask: usize,
    write: usize,
}

impl DelayLine {
    /// Can be read up to `max_delay` samples back.
    pub fn new(max_delay: usize) -> Self {
        let len = (max_delay + 4).next_power_of_two();
        Self { buffer: vec![0.0; len], mask: len - 1, write: 0 }
    }

    pub fn clear(&mut self) {
        self.buffer.fill(0.0);
    }

    #[inline]
    pub fn push(&mut self, x: f32) {
        self.write = (self.write + 1) & self.mask;
        self.buffer[self.write] = x;
    }

    /// `delay` 0 is the sample pushed last.
    #[inline]
    pub fn tap(&self, delay: usize) -> f32 {
        self.buffer[self.write.wrapping_sub(delay) & self.mask]
    }

    /// Fractional read, for delays of at least one sample.
    #[inline]
    pub fn read(&self, delay: f32) -> f32 {
        let delay = delay.clamp(1.0, (self.mask - 2) as f32);
        let whole = delay as usize;
        let t = delay - whole as f32;
        hermite(self.tap(whole - 1), self.tap(whole), self.tap(whole + 1), self.tap(whole + 2), t)
    }
}
