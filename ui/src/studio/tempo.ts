// Beats and bars. A bar has four beats, as in nearly every song that people cut.

import type { Beats, Clip, Tempo } from "../lib/api";

export const BAR = 4;
export const [SLOWEST, FASTEST] = [30, 300];

export const beatOf = (tempo: Tempo) => 60 / tempo.bpm;

/** Beats between two lines of the grid, so that they are never closer than `least` pixels. */
export function gridStep(tempo: Tempo, scale: number, least = 13): number {
  const beat = beatOf(tempo) * scale;
  return [0.25, 0.5, 1, BAR, BAR * 4, BAR * 16, BAR * 64].find((step) => step * beat >= least) ?? BAR * 256;
}

/** Moment of the line closest to `at`. */
export function nearestLine(tempo: Tempo, at: number, step = 1): number {
  const length = beatOf(tempo) * step;
  const line = tempo.start + Math.round((at - tempo.start) / length) * length;
  return line < -1e-6 ? line + length : line;
}

/** The first moment of a bar, as early as it can be. */
export function firstBar(bpm: number, moment: number): number {
  const bar = (60 / bpm) * BAR;
  return ((moment % bar) + bar) % bar;
}

/**
 * How much faster a sound has to go to fit a tempo. Half and double are the same pulse, so it is
 * never sped up or slowed down more than it takes.
 */
export function fitting(bpm: number, wanted: number): number {
  let factor = wanted / bpm;
  while (factor > Math.SQRT2) factor /= 2;
  while (factor < Math.SQRT1_2) factor *= 2;
  return factor;
}

/** Tempo of somebody who taps along, from the moments of the taps in milliseconds. */
export function tapped(taps: number[]): number | null {
  if (taps.length < 3) return null;
  const gaps = taps.slice(1).map((at, index) => at - taps[index]).sort((a, b) => a - b);
  // One tap that came late should not count, so the middle ones decide.
  const middle = gaps.slice(Math.floor(gaps.length / 4), Math.ceil((gaps.length * 3) / 4));
  const bpm = 60000 / (middle.reduce((sum, gap) => sum + gap, 0) / middle.length);
  return tidyBpm(bpm);
}

/** Close to a whole number it is meant to be one. */
export function tidyBpm(bpm: number): number {
  const whole = Math.round(bpm);
  return Math.min(FASTEST, Math.max(SLOWEST, Math.abs(bpm - whole) < 0.25 ? whole : Math.round(bpm * 10) / 10));
}

/** Where the first full bar of a clip begins, in seconds after its start, or its first beat. */
export function firstBeatIn(clip: Clip, beats: Beats): number | null {
  const inside = beats.beats
    .map((moment, index) => ({ bar: (index - beats.downbeat) % BAR === 0, at: (clip.reverse ? clip.from + clip.length * clip.speed - moment : moment - clip.from) / clip.speed }))
    .filter(({ at }) => at >= -0.001 && at < clip.length)
    .sort((a, b) => a.at - b.at);
  return (inside.find(({ bar }) => bar) ?? inside[0])?.at ?? null;
}

const NOTES = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
const SUNG = ["Do", "Do♯", "Re", "Mi♭", "Mi", "Fa", "Fa♯", "Sol", "La♭", "La", "Si♭", "Si"];
/** Languages in which notes have syllables for names. */
const SINGERS = /^(es|fr|it|pt|ro|ca)/;

/** Name of the key note after a change of pitch. */
export function noteName(tonic: number, pitch: number, language: string): string {
  const at = (((tonic + Math.round(pitch)) % 12) + 12) % 12;
  return (SINGERS.test(language) ? SUNG : NOTES)[at];
}
