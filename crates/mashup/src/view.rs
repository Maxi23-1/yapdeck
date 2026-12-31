//! A song seen in bars: where its phrases begin, where a voice can come in and leave, and how
//! exciting each moment is.

use crate::study::{db, lufs, Details, Line, Notes, Tick, BASS, DRUMS, REST, TICKS, VOICE};
use yapdeck_beat::{Label, Song};

#[derive(Clone, Copy, Default)]
pub struct Bar {
    pub loud: [f32; 4],
    pub band: [[f32; 4]; 4],
    /// Voice, bass and rest.
    pub notes: [Notes; 3],
    /// Kick, snare and hat in sixteenths.
    pub hits: [[f32; 16]; 3],
    /// Share of it in which somebody sings.
    pub sung: f32,
}

/// How a voice comes in at the start of a bar, or leaves at the end of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// Beats that the first word comes early, or that the last one runs over. Negative if there is
    /// silence instead.
    pub over: f64,
    /// 1 between sentences, less where there is hardly time to breathe, and 0 in the middle of what
    /// is being said.
    pub clean: f32,
    /// That line.
    pub line: usize,
    /// How much it is the first word of something: the pause before it, against the longest one
    /// around it. 1 where everybody would begin to sing along.
    pub fresh: f32,
}

/// One bit for each bar of a song.
pub type Bars = [u64; 8];

/// Bars that two stretches need to have in common to be the same music, and how much alike what is
/// sung and what is played there has to be. Another take of the same chorus has more than 0.95.
const WINDOW: usize = 4;
const LIKE: [f32; 2] = [0.86, 0.93];

/// A moment that nobody would want to miss.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gem {
    /// Its first bar. It is [`GEM`] bars long.
    pub bar: usize,
    /// Whether it is what is sung there that makes it, or the music.
    pub sung: bool,
    /// 0 to 1.
    pub worth: f32,
}

/// Bars of the best moments.
pub const GEM: usize = 8;

/// Silence after a line, in seconds, that is heard as the end of a sentence, and the least that is
/// more than a breath in the middle of one.
const SENTENCE: f64 = 0.42;
const BREATH: f64 = 0.1;

/// The lines of a singer, without those that hardly anybody hears in the song itself: a chopped
/// sound of a drop, or a breath, that was taken for a voice. On their own and made as loud as a
/// voice they are nothing but noises.
fn clear(lines: &[Line]) -> Vec<Line> {
    /// Decibels below what is usual in the song.
    const FAINT: f32 = 8.0;
    /// Seconds of silence around what stands on its own.
    const ALONE: f64 = 0.3;
    /// Seconds after which it is somebody who whispers a verse.
    const LONG: f64 = 8.0;
    /// Seconds after which it is no longer the same passage.
    const APART: f64 = 6.0;
    let least = high(lines.iter().map(|line| line.loud), 0.8) - FAINT;
    let runs: Vec<&[Line]> = lines.chunk_by(|a, b| b.from - a.to < ALONE).collect();
    let is_faint = |run: &&[Line]| run.iter().all(|line| line.loud < least);
    let passages = runs.chunk_by(|a, b| {
        is_faint(a) == is_faint(b) && (!is_faint(a) || b[0].from - a[a.len() - 1].to < APART)
    });
    let sung = |runs: &&[&[Line]]| {
        let lines = runs.iter().flat_map(|run| run.iter());
        !is_faint(&runs[0]) || lines.map(|line| line.to - line.from).sum::<f64>() > LONG
    };
    passages
        .filter(sung)
        .flatten()
        .copied()
        .flatten()
        .copied()
        .collect()
}

pub struct View<'a> {
    pub song: &'a Song,
    pub details: &'a Details,
    /// What is sung, without what is only left of a voice between the drums.
    pub lines: Vec<Line>,
    /// Beats counted for each beat of the song: 0.5, 1 or 2.
    pub times: f32,
    /// Whether its singer is used. If not, an instrument carries its melody.
    pub sings: bool,
    /// Seconds, at that count.
    pub beats: Vec<f64>,
    /// The beat that opens the first bar.
    pub first: usize,
    pub bars: Vec<Bar>,
    /// 0 to 1, against the rest of the song.
    pub energy: Vec<f32>,
    /// How much each bar belongs to the part that everybody sings along to.
    pub hook: Vec<f32>,
    pub has_drums: Vec<bool>,
    pub has_bass: Vec<bool>,
    pub has_chords: Vec<bool>,
    /// How much the chords and melodies of each bar move, against the rest of the song, 0 to 1.
    pub busy: Vec<f32>,
    /// Whether the music stops for a moment.
    pub stops: Vec<bool>,
    /// Bars since the last phrase began, for each bar.
    pub since: Vec<usize>,
    /// How a voice can come in before each bar, and leave there. One more than there are bars.
    pub entries: Vec<Option<Edge>>,
    pub exits: Vec<Option<Edge>>,
    /// The first bar with anything to hear, and the one after the last.
    pub begins: usize,
    pub ends: usize,
    /// How much the song itself lands on each bar, as on the first one of a drop, 0 to 1.
    pub lands: Vec<f32>,
    /// The best moments, the very best one first.
    pub gems: Vec<Gem>,
    /// For each bar, all those in which the same is sung, and all those in which the same is
    /// played. Nobody wants to hear the fourth chorus as if it was something new.
    pub alike: [Vec<Bars>; 2],
    /// Loudness of drums, bass and rest in the loud parts, in LUFS.
    pub loud: f32,
}

pub fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let mean = |x: &[f32]| x.iter().sum::<f32>() / x.len() as f32;
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (a, b) in a.iter().zip(b) {
        let (a, b) = (a - ma, b - mb);
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    if aa * bb > 1e-20 {
        ab / (aa * bb).sqrt()
    } else {
        0.0
    }
}

/// Place of each value among all of them, 0 to 1.
fn ranks(values: &[f32]) -> Vec<f32> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let last = values.len().saturating_sub(1).max(1) as f32;
    values
        .iter()
        .map(|value| sorted.partition_point(|x| x < value) as f32 / last)
        .collect()
}

fn high(values: impl Iterator<Item = f32>, share: f32) -> f32 {
    let mut sorted: Vec<f32> = values.collect();
    sorted.sort_by(f32::total_cmp);
    let at = (sorted.len().saturating_sub(1) as f32 * share) as usize;
    sorted.get(at).copied().unwrap_or(0.0)
}

impl<'a> View<'a> {
    pub fn new(song: &'a Song, details: &'a Details, times: f32, sings: bool) -> Self {
        let ticks_in_bar = (4.0 * TICKS as f32 / times) as usize;
        let mut downbeat = song.downbeat.min(details.beats.len());
        if times < 1.0 {
            // Two bars become one. More parts begin on the first of the two than on the second.
            let bar_of = |time: f64| {
                let beat = details.beats.partition_point(|x| *x < time - 0.1);
                (beat as i64 - downbeat as i64).div_euclid(4)
            };
            let odd = song
                .sections
                .iter()
                .filter(|s| bar_of(s.from) % 2 != 0)
                .count();
            if odd * 2 > song.sections.len() {
                downbeat += 4;
            }
        }
        let (beats, first): (Vec<f64>, usize) = if times > 1.0 {
            let doubled = details
                .beats
                .windows(2)
                .flat_map(|w| [w[0], (w[0] + w[1]) / 2.0]);
            (
                doubled.chain(details.beats.last().copied()).collect(),
                downbeat * 2,
            )
        } else if times < 1.0 {
            let from = downbeat % 2;
            let halved = details
                .beats
                .iter()
                .skip(from)
                .step_by(2)
                .copied()
                .collect();
            (halved, downbeat / 2)
        } else {
            (details.beats.clone(), downbeat)
        };

        let lines = clear(&details.lines);
        let ticks = details.ticks.get(downbeat * TICKS..).unwrap_or(&[]);
        let bars: Vec<Bar> = ticks
            .chunks_exact(ticks_in_bar)
            .enumerate()
            .map(|(n, ticks)| {
                let mut bar = Bar::default();
                let share = 1.0 / ticks.len() as f32;
                for (at, tick) in ticks.iter().enumerate() {
                    for part in 0..4 {
                        bar.loud[part] += tick.loud[part] * share;
                        for band in 0..4 {
                            bar.band[part][band] += tick.band[part][band] * share;
                        }
                    }
                    for (sum, notes) in bar.notes.iter_mut().zip(&tick.notes) {
                        sum.iter_mut().zip(notes).for_each(|(sum, x)| *sum += x);
                    }
                    for (sum, hits) in bar.hits.iter_mut().zip(&tick.hits) {
                        for (half, hit) in hits.iter().enumerate() {
                            sum[(at * 2 + half) * 16 / (ticks_in_bar * 2)] += hit;
                        }
                    }
                }
                let (from, to) = (first + n * 4, first + n * 4 + 4);
                if let (Some(from), Some(to)) = (beats.get(from), beats.get(to)) {
                    let sung = |line: &Line| (line.to.min(*to) - line.from.max(*from)).max(0.0);
                    bar.sung = (lines.iter().map(sung).sum::<f64>() / (to - from)) as f32;
                }
                bar
            })
            .collect();

        let mut view = Self {
            song,
            details,
            lines,
            times,
            sings,
            beats,
            first,
            energy: Vec::new(),
            hook: Vec::new(),
            has_drums: Vec::new(),
            has_bass: Vec::new(),
            has_chords: Vec::new(),
            busy: Vec::new(),
            stops: Vec::new(),
            since: Vec::new(),
            entries: Vec::new(),
            exits: Vec::new(),
            begins: 0,
            ends: 0,
            lands: Vec::new(),
            gems: Vec::new(),
            alike: Default::default(),
            // Where there is hardly anything but a voice, what is left of the music stays quiet.
            loud: if details.split {
                details.music.max(lufs(details.voice_top) - 12.0)
            } else {
                details.music
            },
            bars,
        };
        let moves: Vec<f32> = ticks
            .chunks_exact(ticks_in_bar)
            .map(|ticks| {
                let turns = ticks.windows(2).map(|pair| {
                    let like = correlation(&pair[0].notes[2], &pair[1].notes[2]);
                    (1.0 - like) * (pair[1].band[REST][1] + pair[1].band[REST][2]).sqrt()
                });
                turns.sum()
            })
            .collect();
        view.busy = ranks(&moves);
        // A last bar without its end is of no use.
        view.stops = ticks
            .chunks_exact(ticks_in_bar)
            .map(|ticks| {
                let music = |tick: &Tick| tick.loud[DRUMS] + tick.loud[BASS] + tick.loud[REST];
                ticks
                    .iter()
                    .any(|tick| lufs(music(tick)) < details.music - 18.0)
            })
            .collect();
        while view.first + view.bars.len() * 4 >= view.beats.len() && !view.bars.is_empty() {
            view.bars.pop();
        }
        view.alike = [0, 2].map(|part| view.find_alike(part, ticks, ticks_in_bar));
        view.rate();
        view.find_phrases();
        view.find_edges();
        view.find_moments();
        view
    }

    /// Seconds that the song rings on after its last bar.
    pub fn tail(&self) -> f64 {
        (self.song.end - self.time(self.bar_beat(self.ends))).max(0.0)
    }

    /// The bar line after which nobody sings any more. Nothing if nobody does.
    pub fn last_word(&self) -> Option<usize> {
        let line = self.lines.last().filter(|_| self.sings)?;
        let bars = (self.beat_at(line.to) - self.first as f64 - 2.0) / 4.0;
        Some((bars.ceil().max(0.0) as usize).min(self.len()))
    }

    /// Compares every stretch of the song with every other one, note by note.
    fn find_alike(&self, part: usize, ticks: &[Tick], in_bar: usize) -> Vec<Bars> {
        let count = self.len();
        let level = [VOICE, BASS, REST][part];
        let rows: Vec<Vec<f32>> = ticks
            .chunks_exact(in_bar)
            .take(count)
            .map(|ticks| {
                let mut row = Vec::with_capacity(in_bar * 12);
                for tick in ticks {
                    let notes = &tick.notes[part];
                    let size = notes.iter().map(|x| x * x).sum::<f32>().sqrt();
                    let by = tick.loud[level].sqrt() / size.max(1e-6);
                    row.extend(notes.iter().map(|x| x * by));
                }
                let size = row.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
                row.iter_mut().for_each(|x| *x /= size);
                row
            })
            .collect();
        let is_there = |bar: usize| part != 0 || self.sings && self.bars[bar].sung > 0.25;
        let mut alike = vec![[0u64; 8]; count];
        for (bar, bits) in alike.iter_mut().enumerate().take(512) {
            bits[bar / 64] |= 1 << (bar % 64);
        }
        for by in 2..count.min(512).saturating_sub(WINDOW - 1) {
            let like: Vec<f32> = rows
                .iter()
                .zip(&rows[by..])
                .map(|(a, b)| a.iter().zip(b).map(|(a, b)| a * b).sum())
                .collect();
            for (at, window) in like.windows(WINDOW).enumerate() {
                if window.iter().sum::<f32>() < LIKE[part / 2] * WINDOW as f32 {
                    continue;
                }
                for a in (at..at + WINDOW).filter(|a| a + by < 512) {
                    let b = a + by;
                    if is_there(a) && is_there(b) {
                        alike[a][b / 64] |= 1 << (b % 64);
                        alike[b][a / 64] |= 1 << (a % 64);
                    }
                }
            }
        }
        alike
    }

    /// All bars that sound like those of a stretch, with itself.
    pub fn like(&self, sung: bool, from: usize, bars: usize) -> Bars {
        let alike = &self.alike[usize::from(!sung)];
        let mut all = [0; 8];
        for bits in alike.iter().skip(from).take(bars) {
            all.iter_mut().zip(bits).for_each(|(all, x)| *all |= x);
        }
        all
    }

    /// Share of some bars in which hardly anything is left of what plays around it, for longer than
    /// from one hit to the next.
    pub fn gaps(&self, parts: &[usize], from: usize, bars: usize) -> f32 {
        /// Against the loud moments, and in half beats.
        const LEFT: f32 = 0.06;
        const LONG: usize = 3;
        let (from, to) = (self.bar_beat(from), self.bar_beat(from + bars));
        let music = |tick: &Tick| parts.iter().map(|part| tick.loud[*part]).sum::<f32>();
        let levels: Vec<f32> = (0..((to - from) * 2.0) as usize)
            .filter_map(|half| self.tick(from + half as f64 / 2.0 + 0.1).map(music))
            .collect();
        let top = high(levels.iter().copied(), 0.9);
        let gone: usize = levels
            .chunk_by(|a, b| (*a < top * LEFT) == (*b < top * LEFT))
            .filter(|run| run[0] < top * LEFT && run.len() >= LONG)
            .map(<[f32]>::len)
            .sum();
        gone as f32 / levels.len().max(1) as f32
    }

    /// What is said between two real pauses, with the number of its first line.
    pub fn phrases(&self) -> Vec<(usize, Line)> {
        /// Seconds. Lines are also cut in the middle of what a rapper says.
        const PAUSE: f64 = 0.2;
        let power = |line: &Line| 10f32.powf(line.loud / 10.0) * (line.to - line.from) as f32;
        let mut phrases: Vec<(usize, Line, f32, f64)> = Vec::new();
        for (n, line) in self.lines.iter().enumerate() {
            let long = line.to - line.from;
            match phrases.last_mut() {
                Some(last) if line.from - last.1.to < PAUSE => {
                    last.1.to = line.to;
                    last.2 += power(line);
                    last.3 += long;
                }
                _ => phrases.push((n, *line, power(line), long)),
            }
        }
        let whole = |(n, line, sum, long): (usize, Line, f32, f64)| {
            let loud = 10.0 * (sum / long as f32).max(1e-9).log10();
            (n, Line { loud, ..line })
        };
        phrases.into_iter().map(whole).collect()
    }

    /// What can stand on its own and be understood by somebody who has not heard anything yet: it
    /// begins where the song says something new, and it is said to the end. With the number of its
    /// first line, and how well it does that.
    pub fn calls(&self) -> Vec<(usize, Line, f32)> {
        /// Beats that it may take.
        const LEAST: f64 = 2.0;
        const MOST: f64 = 9.0;
        let lines = &self.lines;
        let air = |next: usize| match (next.checked_sub(1), lines.get(next)) {
            (Some(last), Some(next)) => {
                let pause = next.from - lines[last].to;
                ((pause - BREATH) / (SENTENCE - BREATH)).clamp(0.0, 1.0) as f32
            }
            _ => 1.0,
        };
        // How much a phrase of the song begins with a word, which may come a little early.
        let opens = |line: &Line| {
            let at = self.beat_at(line.from) - self.first as f64;
            let bar = ((at + 0.5) / 4.0).round().max(0.0);
            let off = at - bar * 4.0;
            match self.since.get(bar as usize).map(|since| since % 8) {
                Some(_) if !(-2.0..=1.5).contains(&off) => -0.1,
                Some(0) => 0.5,
                Some(4) => 0.35,
                Some(2 | 6) => 0.1,
                _ => -0.3,
            }
        };
        let mut calls = Vec::new();
        for (n, first) in lines.iter().enumerate() {
            // A pause says more about it than the place in the bar.
            let begins = 0.65 * air(n) + 0.8 * opens(first);
            if begins < 0.45 {
                continue;
            }
            let from = self.beat_at(first.from);
            let best = (n..lines.len())
                .map(|last| (last, self.beat_at(lines[last].to) - from))
                .take_while(|(_, beats)| *beats <= MOST)
                .filter(|(last, beats)| *beats >= LEAST && air(last + 1) > 0.33)
                .map(|(last, beats)| (last, air(last + 1) + 0.05 * beats as f32))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((last, _)) = best else { continue };
            let said = &lines[n..=last];
            let power = |line: &Line| 10f32.powf(line.loud / 10.0) * (line.to - line.from) as f32;
            let long: f64 = said.iter().map(|line| line.to - line.from).sum();
            let sum: f32 = said.iter().map(power).sum();
            let whole = Line {
                from: first.from,
                to: lines[last].to,
                loud: 10.0 * (sum / long as f32).max(1e-9).log10(),
            };
            calls.push((n, whole, 0.6 * begins + 0.4 * air(last + 1)));
        }
        calls
    }

    /// The line that ends the sentence which is being sung at the end of a bar, unless that takes
    /// too long to wait for.
    pub fn sentence_end(&self, bar: usize) -> Option<usize> {
        /// Seconds of silence after which it was the end.
        const PAUSE: f64 = 0.3;
        /// Beats that it may take.
        const MOST: f64 = 14.0;
        let lines = &self.lines;
        let until = self.bar_beat(bar) + MOST;
        let is_end = |line: &usize| {
            let next = lines.get(line + 1);
            next.is_none_or(|next| next.from - lines[*line].to >= PAUSE)
        };
        let line = (self.exits[bar]?.line..lines.len()).find(is_end)?;
        (self.beat_at(lines[line].to) < until).then_some(line)
    }

    /// The line that ended the last sentence before that one, unless it was too long ago.
    pub fn sentence_before(&self, bar: usize) -> Option<usize> {
        /// Seconds of silence after which it was the end.
        const PAUSE: f64 = 0.2;
        /// Beats that may stay without a voice.
        const MOST: f64 = 8.0;
        let lines = &self.lines;
        let from = self.bar_beat(bar) - MOST;
        let is_end = |line: &usize| lines[line + 1].from - lines[*line].to >= PAUSE;
        let line = (0..self.exits[bar]?.line).rev().find(is_end)?;
        (self.beat_at(lines[line].to) > from).then_some(line)
    }

    /// Where the song itself begins and ends, lands, and is at its best.
    fn find_moments(&mut self) {
        let count = self.len();
        let floor = 10f32.powf((self.loud + 0.691) / 10.0) * 0.002;
        let is_there = |bar: &Bar| bar.loud.iter().sum::<f32>() > floor;
        self.begins = self.bars.iter().position(is_there).unwrap_or(0);
        self.ends = self
            .bars
            .iter()
            .rposition(is_there)
            .map_or(count, |at| at + 1);

        let mean = |x: &[f32]| x.iter().sum::<f32>() / x.len().max(1) as f32;
        self.lands = (0..count)
            .map(|at| {
                if at < 4 || at + 4 > count || self.since[at] % 4 != 0 {
                    return 0.0;
                }
                let after = mean(&self.energy[at..at + 4]);
                let jump = after - mean(&self.energy[at - 2..at]);
                let back = |has: &[bool]| has[at] && has[at + 1] && !(has[at - 1] && has[at - 2]);
                let bass = if back(&self.has_bass) { 0.35 } else { 0.0 };
                let drums = if back(&self.has_drums) { 0.25 } else { 0.0 };
                let held = if self.stops[at - 1] { 0.15 } else { 0.0 };
                let is_strong = ((after - 0.55) / 0.25).clamp(0.0, 1.0);
                ((1.6 * jump).max(0.0) + bass + drums + held).min(1.0) * is_strong
            })
            .collect();

        let mut found: Vec<Gem> = Vec::new();
        for bar in (0..count.saturating_sub(GEM - 1)).filter(|bar| self.since[*bar] % 4 == 0) {
            let whole = bar..bar + GEM;
            let hook = mean(&self.hook[whole.clone()]);
            let sung = mean(
                &self.bars[whole.clone()]
                    .iter()
                    .map(|x| x.sung)
                    .collect::<Vec<_>>(),
            );
            let starts = if self.since[bar] % 8 == 0 { 0.06 } else { 0.0 };
            if self.sings && sung > 0.35 {
                let clean = |edge: Option<Edge>| edge.map_or(0.0, |edge| edge.clean);
                let edges = 0.1 * (clean(self.entries[bar]) + clean(self.exits[bar + GEM]));
                found.push(Gem {
                    bar,
                    sung: true,
                    worth: hook + starts + edges,
                });
            }
            // A drop without words, which says everything with its melody.
            if !self.sings || sung < 0.3 {
                let energy = mean(&self.energy[whole]);
                found.push(Gem {
                    bar,
                    sung: false,
                    worth: 0.55 * hook + 0.35 * energy + 0.2 * self.lands[bar] + starts,
                });
            }
        }
        found.sort_by(|a, b| b.worth.total_cmp(&a.worth));
        let mut gems: Vec<Gem> = Vec::new();
        for gem in found {
            let of_kind = || gems.iter().filter(|other| other.sung == gem.sung);
            let best = of_kind().map(|other| other.worth).fold(0.0, f32::max);
            let is_new = gems.iter().all(|other| {
                other.bar.abs_diff(gem.bar) >= GEM
                    && !(other.sung == gem.sung && self.is_same(*other, gem))
            });
            let most = if gem.sung { 3 } else { 2 };
            if of_kind().count() < most && gem.worth > best * 0.72 && gem.worth > 0.45 && is_new {
                gems.push(gem);
            }
        }
        self.gems = gems;
    }

    /// Whether two moments are the same one, played again.
    fn is_same(&self, a: Gem, b: Gem) -> bool {
        let part = if a.sung { 0 } else { 2 };
        let like: f32 = (0..GEM)
            .map(|n| {
                let notes = |gem: Gem| &self.bars[gem.bar + n].notes[part];
                correlation(notes(a), notes(b))
            })
            .sum();
        like > 0.9 * GEM as f32
    }

    pub fn len(&self) -> usize {
        self.bars.len()
    }

    /// The moment of a beat, in seconds. The pulse goes on before the first and after the last.
    pub fn time(&self, beat: f64) -> f64 {
        let last = self.beats.len() - 1;
        let at = (beat.floor().max(0.0) as usize).min(last - 1);
        self.beats[at] + (beat - at as f64) * (self.beats[at + 1] - self.beats[at])
    }

    /// Which beat a moment is at.
    pub fn beat_at(&self, time: f64) -> f64 {
        let last = self.beats.len() - 1;
        let at = self.beats.partition_point(|x| *x <= time).clamp(1, last) - 1;
        at as f64 + (time - self.beats[at]) / (self.beats[at + 1] - self.beats[at])
    }

    /// What there is at a beat.
    pub fn tick(&self, beat: f64) -> Option<&Tick> {
        let time = self.time(beat) + 1e-3;
        let beats = &self.details.beats;
        let at = beats.partition_point(|x| *x <= time).checked_sub(1)?;
        let (from, to) = (beats[at], *beats.get(at + 1)?);
        let half = ((time - from) / (to - from) * TICKS as f64) as usize;
        self.details.ticks.get(at * TICKS + half.min(TICKS - 1))
    }

    pub fn bar_beat(&self, bar: usize) -> f64 {
        (self.first + bar * 4) as f64
    }

    /// Beats in a minute, at its own speed.
    pub fn bpm(&self) -> f64 {
        let last = self.beats.len() - 1;
        60.0 * last as f64 / (self.beats[last] - self.beats[0])
    }

    /// Loudness of some of its parts in some of its bars, in LUFS.
    pub fn loudness(&self, bars: std::ops::Range<usize>, parts: &[usize]) -> f32 {
        let bars = &self.bars[bars.start.min(self.len())..bars.end.min(self.len())];
        let sum: f32 = bars
            .iter()
            .flat_map(|bar| parts.iter().map(|part| bar.loud[*part]))
            .sum();
        lufs(sum / bars.len().max(1) as f32)
    }

    /// How strong a part is in some of its bars, 1 for as loud as all the music of the song.
    pub fn weight(&self, part: usize, from: usize, bars: usize) -> f32 {
        let level = self.loudness(from..from + bars, &[part]);
        10f32.powf((level - self.loud) / 10.0)
    }

    /// Share of some bars in which a part can be heard.
    pub fn there(&self, part: usize, from: usize, bars: usize) -> f32 {
        let count = (from..(from + bars).min(self.len()))
            .filter(|bar| match part {
                DRUMS => self.has_drums[*bar],
                BASS => self.has_bass[*bar],
                REST => self.has_chords[*bar],
                _ => self.sings && self.bars[*bar].sung > 0.2,
            })
            .count();
        count as f32 / bars.max(1) as f32
    }

    /// Whether a part goes on for four bars anywhere, so that it can be lent to another song.
    pub fn offers(&self, part: usize) -> bool {
        (0..self.len().saturating_sub(3)).any(|at| self.there(part, at, 4) == 1.0)
    }

    fn rate(&mut self) {
        let bars = &self.bars;
        let near = |at: usize, value: &dyn Fn(&Bar) -> f32| {
            let around = &bars[at.saturating_sub(1)..(at + 2).min(bars.len())];
            around.iter().map(value).sum::<f32>() / around.len() as f32
        };
        // What is left in an empty part after a song was taken apart must not pass for music.
        let traces = 10f32.powf((self.loud + 0.691) / 10.0) * 0.004;
        let level = |value: &dyn Fn(&Bar) -> f32| -> Vec<bool> {
            let top = high(bars.iter().map(value), 0.9);
            let floor = (top * 0.05).max(3e-6).max(traces);
            bars.iter().map(|bar| value(bar) > floor).collect()
        };
        if self.details.split {
            self.has_drums = level(&|bar| bar.loud[DRUMS]);
            self.has_bass = level(&|bar| bar.loud[BASS]);
        } else {
            // In a whole song, drums are what hits, and a bass is whatever is deep.
            let hits: Vec<f32> = bars
                .iter()
                .map(|bar| bar.hits.iter().flatten().sum::<f32>())
                .collect();
            let least = high(hits.iter().copied(), 0.9) * 0.4;
            self.has_drums = hits.iter().map(|x| *x > least.max(1e-6)).collect();
            self.has_bass = level(&|bar| bar.band[REST][0]);
        }
        self.has_chords = level(&|bar| bar.loud[REST]);
        let all: Vec<f32> = (0..bars.len())
            .map(|at| db(near(at, &|bar| bar.loud.iter().sum())))
            .collect();
        let top = high(all.iter().copied(), 0.95);
        self.energy = ranks(&all)
            .into_iter()
            .zip(&all)
            .map(|(rank, level)| 0.5 * rank + 0.5 * (1.0 + (level - top) / 10.0).clamp(0.0, 1.0))
            .collect();

        // What comes back with the same melody is likely to be the chorus.
        let similar = |a: usize, b: usize| -> f32 {
            let sum: f32 = (0..4)
                .map(|n| {
                    let (a, b) = (&bars[a + n], &bars[b + n]);
                    let part = if self.sings { 0 } else { 2 };
                    let both = a.sung.min(b.sung).max(if part == 0 { 0.0 } else { 1.0 });
                    correlation(&a.notes[part], &b.notes[part]).max(0.0) * both.min(1.0)
                })
                .sum();
            sum / 4.0
        };
        let count = bars.len().saturating_sub(3);
        let again: Vec<f32> = (0..count)
            .map(|a| {
                let mut best: Vec<f32> = (0..count)
                    .filter(|b| a.abs_diff(*b) >= 8)
                    .map(|b| similar(a, b))
                    .collect();
                best.sort_by(|a, b| b.total_cmp(a));
                best.iter().take(2).sum::<f32>() / 2.0
            })
            .collect();
        let again = ranks(&again);
        self.hook = (0..bars.len())
            .map(|at| {
                let from = at.saturating_sub(3).min(count.saturating_sub(1));
                let covering = &again[from..(at + 1).clamp(from, count)];
                let again = covering.iter().sum::<f32>() / covering.len().max(1) as f32;
                let time = self.time(self.bar_beat(at) + 2.0);
                let section = self
                    .song
                    .sections
                    .iter()
                    .find(|s| (s.from..s.to).contains(&time));
                let peak = match section.map(|section| section.label) {
                    Some(Label::Peak) => 1.0,
                    Some(Label::Build | Label::Verse) => 0.35,
                    None => 0.5,
                    _ => 0.0,
                };
                0.35 * self.energy[at] + 0.3 * again + 0.25 * peak + 0.1 * bars[at].sung.min(1.0)
            })
            .collect();
    }

    /// Cuts the song where something new begins, preferring lengths that music is made of.
    fn find_phrases(&mut self) {
        let count = self.len();
        let mut rows: Vec<Vec<f32>> = self
            .bars
            .iter()
            .map(|bar| {
                let mut row = Vec::with_capacity(20);
                let size = bar.notes[2]
                    .iter()
                    .chain(&bar.notes[1])
                    .map(|x| x * x)
                    .sum::<f32>()
                    .sqrt();
                row.extend((0..12).map(|n| (bar.notes[2][n] + bar.notes[1][n]) / size.max(1e-6)));
                row.extend(bar.loud.iter().map(|x| db(*x).max(-60.0)));
                row.extend(
                    (0..4).map(|b| db(bar.band.iter().map(|part| part[b]).sum()).max(-60.0)),
                );
                row
            })
            .collect();
        for column in 0..rows.first().map_or(0, Vec::len) {
            let mean = rows.iter().map(|row| row[column]).sum::<f32>() / count as f32;
            let spread = rows
                .iter()
                .map(|row| (row[column] - mean).powi(2))
                .sum::<f32>();
            let spread = (spread / count as f32).sqrt().max(1e-3);
            let weight = [0.35, 1.5, 0.7][usize::from(column >= 12) + usize::from(column >= 16)];
            rows.iter_mut()
                .for_each(|row| row[column] = (row[column] - mean) / spread * weight);
        }
        let close = |a: usize, b: usize| {
            let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
            let (a, b) = (&rows[a], &rows[b]);
            dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-6)
        };
        let novelty = |at: usize, width: usize| -> f32 {
            let (from, to) = (at.saturating_sub(width), (at + width).min(count));
            if at - from < 2 || to - at < 2 {
                return 0.0;
            }
            let mean = |a: std::ops::Range<usize>, b: std::ops::Range<usize>| {
                let pairs = (a.len() * b.len()) as f32;
                a.flat_map(|a| b.clone().map(move |b| (a, b)))
                    .map(|(a, b)| close(a, b))
                    .sum::<f32>()
                    / pairs
            };
            mean(from..at, from..at) + mean(at..to, at..to) - 2.0 * mean(from..at, at..to)
        };
        let mut new: Vec<f32> = (0..count)
            .map(|at| 0.5 * novelty(at, 4) + 0.5 * novelty(at, 8))
            .collect();
        let top = high(new.iter().copied(), 0.95).max(1e-3);
        for (at, new) in new.iter_mut().enumerate() {
            *new = (*new / top).clamp(0.0, 1.5);
            for part in [DRUMS, BASS] {
                let has = if part == DRUMS {
                    &self.has_drums
                } else {
                    &self.has_bass
                };
                let steady = |bars: std::ops::Range<usize>, on: bool| {
                    has.get(bars).is_some_and(|x| x.iter().all(|x| *x == on))
                };
                let changes = at >= 2
                    && (steady(at - 2..at, false) && steady(at..at + 2, true)
                        || steady(at - 2..at, true) && steady(at..at + 2, false));
                *new += if changes { 0.4 } else { 0.0 };
            }
        }
        for section in &self.song.sections {
            let bar = (self.beat_at(section.from) - self.first as f64) / 4.0;
            if (0.0..count as f64 - 0.5).contains(&bar) {
                new[bar.round() as usize] += 0.6;
            }
        }

        // The best way to get to each bar, and where its last phrase began.
        let mut best = vec![(f32::MIN, 0usize); count + 1];
        best[0] = (0.0, 0);
        for to in 1..=count {
            for from in to.saturating_sub(32)..to {
                let length = to - from;
                let usual = match length {
                    _ if from == 0 || to == count => -0.2,
                    4 => -0.25,
                    8 => 0.2,
                    16 => 0.3,
                    12 => -0.05,
                    24 | 32 => 0.1,
                    x if x % 2 == 0 => -0.6,
                    _ => -1.2,
                };
                let score = best[from].0 + usual + new.get(to).copied().unwrap_or(0.0);
                if score > best[to].0 {
                    best[to] = (score, from);
                }
            }
        }
        self.since = vec![0; count];
        let mut to = count;
        while to > 0 {
            let from = best[to].1;
            // What comes before the first phrase is counted from its end.
            let from_end = from == 0;
            for (n, since) in self.since[from..to].iter_mut().enumerate() {
                *since = if from_end {
                    (8 - (to - from - n) % 8) % 8
                } else {
                    n
                };
            }
            to = from;
        }
    }

    fn find_edges(&mut self) {
        let count = self.len();
        let lines = &self.lines;
        let in_beats: Vec<(f64, f64)> = lines
            .iter()
            .map(|line| (self.beat_at(line.from), self.beat_at(line.to)))
            .collect();
        // How much of a pause there is between a line and the next one, in seconds.
        let pause = |next: usize| match (next.checked_sub(1), lines.get(next)) {
            (Some(last), Some(next)) => next.from - lines[last].to,
            _ => f64::MAX,
        };
        let clean = |next: usize| {
            let share = (pause(next) - BREATH) / (SENTENCE - BREATH);
            share.clamp(0.0, 1.0) as f32
        };
        // The first line of a verse has more air before it than the ones that follow.
        let fresh = |line: usize| {
            const MOST: f64 = 1.2;
            /// Beats around it.
            const NEAR: f64 = 18.0;
            let at = in_beats[line].0;
            let from = in_beats.partition_point(|other| other.0 < at - NEAR);
            let to = in_beats.partition_point(|other| other.0 < at + NEAR);
            let longest = (from..to).map(&pause).fold(0.1, f64::max);
            (pause(line).min(MOST) / longest.min(MOST)) as f32
        };
        let mut entries = Vec::with_capacity(count + 1);
        let mut exits = Vec::with_capacity(count + 1);
        for bar in 0..=count {
            let at = self.bar_beat(bar);
            if !self.sings || in_beats.is_empty() {
                let edge = Some(Edge {
                    over: -0.5,
                    clean: 1.0,
                    line: 0,
                    fresh: 1.0,
                });
                entries.push(edge);
                exits.push(edge);
                continue;
            }
            // Around a bar line, the longest pause is where one sentence ends and the next one begins.
            // A word or two may come before it, or run over it.
            let near = in_beats.partition_point(|line| line.0 < at - 3.5);
            let entry = (near..in_beats.len())
                .take_while(|n| in_beats[*n].0 < at + 6.0)
                .map(|n| {
                    let over = at - in_beats[n].0;
                    let far = (over.max(0.0) * 0.07 + (-over).max(0.0) * 0.05) as f32;
                    // What is sung between the bar line and here would be missed.
                    let missed = in_beats[near..n].iter().filter(|line| line.1 > at + 0.5);
                    let missed = missed.count() as f32 * 0.12;
                    let edge = Edge {
                        over,
                        clean: clean(n),
                        line: n,
                        fresh: fresh(n),
                    };
                    (edge.clean + 0.3 * edge.fresh - far - missed, edge)
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|best| best.1)
                .or_else(|| {
                    // Nobody sings for a while.
                    let line = in_beats.get(near)?;
                    Some(Edge {
                        over: at - line.0,
                        clean: clean(near),
                        line: near,
                        fresh: fresh(near),
                    })
                });
            entries.push(entry);
            let after = in_beats.partition_point(|line| line.1 <= at + 2.0);
            let exit = (0..after)
                .rev()
                .take_while(|n| in_beats[*n].1 > at - 3.5)
                .map(|n| {
                    let over = in_beats[n].1 - at;
                    let far = (over.max(0.0) * 0.08 + (-over).max(0.0) * 0.04) as f32;
                    let edge = Edge {
                        over,
                        clean: clean(n + 1),
                        line: n,
                        fresh: 1.0,
                    };
                    (edge.clean - far, edge)
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|best| best.1)
                .or_else(|| {
                    let line = after.checked_sub(1)?;
                    // A line that goes on across the bar line cannot be left there.
                    let goes_on = in_beats.get(after).is_some_and(|next| next.0 < at - 0.5);
                    Some(Edge {
                        over: in_beats[line].1 - at,
                        clean: if goes_on { 0.0 } else { clean(after) },
                        line,
                        fresh: 1.0,
                    })
                });
            exits.push(exit);
        }
        self.entries = entries;
        self.exits = exits;
    }

    /// The part that carries the melody.
    pub fn lead(&self) -> usize {
        if self.sings {
            VOICE
        } else {
            REST
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_of_a_voice_is_not_sung() {
        let line = |from: f64, to: f64, loud: f32| Line { from, to, loud };
        let verse = |from: f64, loud: f32| {
            (0..8).map(move |n| line(from + n as f64 * 2.0, from + n as f64 * 2.0 + 1.5, loud))
        };
        let mut lines: Vec<Line> = verse(0.0, -14.0).collect();
        // Chopped sounds of a drop, far from everything else.
        lines.extend([line(40.0, 43.0, -23.0), line(44.0, 45.0, -24.5)]);
        // A last word that fades away belongs to its sentence.
        lines.extend([line(50.0, 52.0, -13.0), line(52.02, 53.0, -24.0)]);
        // Somebody who whispers for a whole verse means it.
        lines.extend(verse(70.0, -25.0));
        let left = clear(&lines);
        assert_eq!(left.len(), lines.len() - 2);
        assert!(left.iter().all(|line| !(40.0..46.0).contains(&line.from)));
        assert!(clear(&[]).is_empty());
    }
}
