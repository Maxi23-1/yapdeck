//! Reads a song from any place, through a loop if there is one, with some of its parts turned down.

use crate::{Frame, Track};
use std::sync::Arc;

/// Voice, drums, bass and everything else.
pub const PARTS: usize = 4;
/// Frames over which the end of a loop runs into its beginning.
pub const JOINT: usize = 240;

/// A stretch that repeats, in frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loop {
    pub from: i64,
    pub to: i64,
}

impl Loop {
    pub fn length(&self) -> i64 {
        (self.to - self.from).max(1)
    }

    /// Where in the song a moment past the end of the loop is.
    pub fn wrap(&self, at: f64) -> f64 {
        if at < self.to as f64 {
            return at;
        }
        self.from as f64 + (at - self.from as f64) % self.length() as f64
    }

    fn joint(&self) -> i64 {
        (JOINT as i64).min(self.length() / 4)
    }
}

/// More than this is read in several goes.
pub const PIECE: usize = 1024;

pub struct Tape {
    pub track: Arc<Track>,
    /// How loud each part was at the end of the last block, and how loud it should be.
    now: [f32; PARTS],
    pub parts: [f32; PARTS],
    scratch: Vec<Frame>,
    before: Vec<Frame>,
}

/// Level of a part at the start and at the end of a stretch.
type Slope = (f32, f32);

/// What it costs to read each part. The last one is worked out from the song and the others.
const COST: [usize; PARTS] = [1, 1, 1, 2];

/// The level from which the fewest parts differ. At that level the whole song is taken, and only
/// the others have to be read as well.
fn ground(slopes: [Slope; PARTS]) -> Slope {
    let cost = |ground: Slope| {
        let others = slopes
            .iter()
            .zip(COST)
            .filter(|(slope, _)| **slope != ground);
        let song = usize::from(ground != (0.0, 0.0));
        song + others.map(|(_, cost)| cost).sum::<usize>()
    };
    slopes
        .into_iter()
        .min_by_key(|slope| cost(*slope))
        .unwrap_or((1.0, 1.0))
}

impl Tape {
    pub fn new(
        track: Arc<Track>,
        parts: [f32; PARTS],
        scratch: Vec<Frame>,
        before: Vec<Frame>,
    ) -> Self {
        Self {
            track,
            now: parts,
            parts,
            scratch,
            before,
        }
    }

    pub fn take_apart(self) -> (Arc<Track>, Vec<Frame>, Vec<Frame>) {
        (self.track, self.scratch, self.before)
    }

    /// Fills `out` with what follows frame `from`. Past the end of the loop its beginning comes
    /// again, and the last bit of it already contains what leads up to that beginning.
    pub fn read(&mut self, from: i64, out: &mut [Frame], looped: Option<Loop>) {
        let count = out.len();
        let (start, target) = (self.now, self.parts);
        self.now = target;
        let gains = |at: usize| -> [f32; PARTS] {
            let t = at as f32 / count.max(1) as f32;
            std::array::from_fn(|part| start[part] + (target[part] - start[part]) * t)
        };
        let Some(looped) = looped else {
            return self.plain(from, out, gains(0), gains(count));
        };
        let joint = looped.joint();
        let mut done = 0;
        while done < count {
            let mut at = from + done as i64;
            if at >= looped.to {
                at = looped.from + (at - looped.from) % looped.length();
            }
            let seam = looped.to - joint;
            let left = if at < seam { seam - at } else { looped.to - at };
            let length = (left as usize).min(count - done);
            let (first, last) = (gains(done), gains(done + length));
            let part = &mut out[done..done + length];
            self.plain(at, part, first, last);
            if at >= seam {
                let mut before = std::mem::take(&mut self.before);
                self.plain(at - looped.length(), &mut before[..length], first, last);
                for (n, (frame, lead)) in part.iter_mut().zip(&before).enumerate() {
                    let t = (at - seam + n as i64) as f32 / joint as f32;
                    *frame = [0, 1].map(|side| frame[side] * (1.0 - t) + lead[side] * t);
                }
                self.before = before;
            }
            done += length;
        }
    }

    /// Without a loop, in pieces that fit into the memory there is.
    fn plain(&mut self, from: i64, out: &mut [Frame], first: [f32; PARTS], last: [f32; PARTS]) {
        let count = out.len().max(1) as f32;
        let slope =
            |part: usize, at: usize| first[part] + (last[part] - first[part]) * (at as f32 / count);
        let mut done = 0;
        for piece in out.chunks_mut(PIECE) {
            let next = done + piece.len();
            let slopes = std::array::from_fn(|part| (slope(part, done), slope(part, next)));
            self.piece(from + done as i64, piece, slopes);
            done = next;
        }
    }

    /// The song is the sum of its parts, so turning one down is adding it upside down. That way
    /// nothing is lost, and nothing has to be read, while all of them play.
    fn piece(&mut self, from: i64, out: &mut [Frame], slopes: [Slope; PARTS]) {
        let Some(stems) = self.track.stems.get() else {
            return self.track.pcm.read(from, out);
        };
        let ground = ground(slopes);
        let step = 1.0 / out.len() as f32;
        if ground == (0.0, 0.0) {
            out.fill([0.0; 2]);
        } else {
            self.track.pcm.read(from, out);
            if ground != (1.0, 1.0) {
                for (n, frame) in out.iter_mut().enumerate() {
                    let gain = ground.0 + (ground.1 - ground.0) * (n as f32 * step);
                    *frame = frame.map(|sample| sample * gain);
                }
            }
        }
        for (slope, pcm) in slopes.into_iter().zip(stems) {
            if slope == ground {
                continue;
            }
            let scratch = &mut self.scratch[..out.len()];
            pcm.read(from, scratch);
            let more = (slope.0 - ground.0, slope.1 - ground.1);
            for (n, (frame, stem)) in out.iter_mut().zip(scratch.iter()).enumerate() {
                let gain = more.0 + (more.1 - more.0) * (n as f32 * step);
                frame[0] += stem[0] * gain;
                frame[1] += stem[1] * gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_little_as_possible_is_read() {
        let flat = |levels: [f32; PARTS]| ground(levels.map(|level| (level, level)));
        assert_eq!(flat([1.0; PARTS]), (1.0, 1.0));
        // Without the voice: the song, and the voice upside down.
        assert_eq!(flat([0.0, 1.0, 1.0, 1.0]), (1.0, 1.0));
        // Only the voice, or only the drums: nothing else.
        assert_eq!(flat([1.0, 0.0, 0.0, 0.0]), (0.0, 0.0));
        assert_eq!(flat([0.0, 1.2, 0.0, 0.0]), (0.0, 0.0));
        // Everything but the drums is pushed down.
        assert_eq!(flat([0.7, 1.0, 0.7, 0.7]), (0.7, 0.7));
    }
}
