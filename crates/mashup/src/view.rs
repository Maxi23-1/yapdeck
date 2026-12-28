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
    /// 1 between sentences, less where there is hardly time to breathe.
    pub clean: f32,
    /// That line.
    pub line: usize,
}

pub struct View<'a> {
    pub song: &'a Song,
    pub details: &'a Details,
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
                    bar.sung = (details.lines.iter().map(sung).sum::<f64>() / (to - from)) as f32;
                }
                bar
            })
            .collect();

        let mut view = Self {
            song,
            details,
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
        view.rate();
        view.find_phrases();
        view.find_edges();
        view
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
        let lines = &self.details.lines;
        let in_beats: Vec<(f64, f64)> = lines
            .iter()
            .map(|line| (self.beat_at(line.from), self.beat_at(line.to)))
            .collect();
        let clean = |gap: f64| ((gap - 0.1) / 0.9).clamp(0.25, 1.0) as f32;
        let mut entries = Vec::with_capacity(count + 1);
        let mut exits = Vec::with_capacity(count + 1);
        for bar in 0..=count {
            let at = self.bar_beat(bar);
            if !self.sings {
                let edge = Some(Edge {
                    over: -0.5,
                    clean: 1.0,
                    line: 0,
                });
                entries.push(edge);
                exits.push(edge);
                continue;
            }
            // The first line that is mostly after the bar line, and what is sung before it.
            let next = in_beats.partition_point(|line| line.1 <= at + 0.75);
            let before = next.checked_sub(1).map(|i| in_beats[i]);
            let entry = in_beats.get(next).and_then(|line| {
                let gap = before.map_or(4.0, |before| line.0 - before.1);
                let over = at - line.0;
                (over <= 1.75).then_some(Edge {
                    over,
                    clean: clean(gap),
                    line: next,
                })
            });
            entries.push(entry);
            // The last line that begins clearly before the bar line, and what comes after.
            let after = in_beats.partition_point(|line| line.0 < at - 1.8);
            let exit = after.checked_sub(1).and_then(|i| {
                let line = in_beats[i];
                let gap = in_beats.get(after).map_or(4.0, |next| next.0 - line.1);
                let over = line.1 - at;
                (over <= 2.0).then_some(Edge {
                    over,
                    clean: clean(gap),
                    line: i,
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
