// What can be done to clips. Nothing here changes what it is given: every function returns new
// objects and keeps the untouched ones, so that a step of undo costs next to nothing.

import type { Clip, Id, Line, Project, Track } from "../lib/api";

/** Shortest clip, in seconds. */
export const LEAST = 0.01;
/** Closer than this is the same moment. */
const CLOSE = 0.00005;

/** Moments fall on whole samples, so that the halves of a cut meet exactly. */
export const whole = (seconds: number) => Math.round(seconds * 48000) / 48000;

export const newId = (): Id => crypto.randomUUID().replaceAll("-", "").slice(0, 16);

export const endOf = (clip: Clip) => clip.start + clip.length;

export function lengthOf(tracks: Track[]): number {
  let last = 0;
  for (const track of tracks) for (const clip of track.clips) last = Math.max(last, endOf(clip));
  return last;
}

/** The tracks that are not silent. */
export function heard(tracks: Track[]): Track[] {
  const solo = tracks.some((track) => track.solo);
  return tracks.filter((track) => (solo ? track.solo : true) && !track.muted);
}

export function newTrack(color: number, clips: Clip[] = [], name = ""): Track {
  return { id: newId(), name, color, volume: 1, pan: 0, muted: false, solo: false, effects: [], clips };
}

export function newClip(media: { id: Id; name: string; duration: number }, start: number): Clip {
  return {
    id: newId(), name: media.name, media: media.id, start: whole(start), length: media.duration, from: 0,
    speed: 1, pitch: 0, reverse: false, gain: 1, fadeIn: 0, fadeOut: 0, points: [], sweep: [], bass: [], effects: [],
  };
}

/** The lines that can be drawn over a clip, and what each of them means as long as it is empty. */
export const LINES = { points: 1, sweep: 0, bass: 1 } as const;
export type LineName = keyof typeof LINES;
const NAMES = Object.keys(LINES) as LineName[];

/** The value of a line, `at` seconds after the start of the clip. */
export function lineAt(points: Line, at: number, rest = 1): number {
  if (!points.length) return rest;
  const next = points.findIndex((point) => point[0] > at);
  if (next === 0) return points[0][1];
  if (next < 0) return points[points.length - 1][1];
  const [[t0, a], [t1, b]] = [points[next - 1], points[next]];
  return a + ((b - a) * (at - t0)) / (t1 - t0);
}

const ease = (t: number) => t * t * (3 - 2 * t);

/** Level at a moment, with the fades. The Rust side computes the same. */
export function envelope(clip: Clip, at: number): number {
  let level = lineAt(clip.points, at);
  if (at < clip.fadeIn) level *= ease(Math.max(0, at / clip.fadeIn));
  const left = clip.length - at;
  if (left < clip.fadeOut) level *= ease(Math.max(0, left / clip.fadeOut));
  return level;
}

/** The moment in the recording that is heard `at` seconds after the start of the clip. */
export const sourceAt = (clip: Clip, at: number) => clip.from + (clip.reverse ? clip.length - at : at) * clip.speed;

/** The stretch of the recording that a clip shows. */
export const stretchOf = (clip: Clip): [number, number] => [clip.from, clip.from + clip.length * clip.speed];

const eachLine = (clip: Clip, change: (line: Line, name: LineName) => Line) =>
  Object.fromEntries(NAMES.map((name) => [name, change(clip[name], name)])) as Pick<Clip, LineName>;

/**
 * Only what is heard between `a` and `b`, seconds after the start of the clip. Both may lie outside
 * of it, to bring back what was trimmed before.
 */
export function slice(clip: Clip, a: number, b: number): Clip {
  const length = b - a;
  const cut = (line: Line): Line => {
    if (!line.length) return line;
    const inner = line.filter(([at]) => at > a + CLOSE && at < b - CLOSE).map(([at, value]): [number, number] => [at - a, value]);
    return [[0, lineAt(line, a)], ...inner, [length, lineAt(line, b)]];
  };
  return {
    ...clip,
    ...eachLine(clip, cut),
    start: clip.start + a,
    length,
    from: Math.max(0, clip.reverse ? clip.from + (clip.length - b) * clip.speed : clip.from + a * clip.speed),
    fadeIn: a <= CLOSE ? Math.min(clip.fadeIn, length) : 0,
    fadeOut: b >= clip.length - CLOSE ? Math.min(clip.fadeOut, length) : 0,
  };
}

/** Moves the edges of a clip, as far as its recording goes. The fades stay. */
export function trim(clip: Clip, start: number, end: number, duration: number): Clip {
  const [before, after] = clip.reverse
    ? [duration - clip.from - clip.length * clip.speed, clip.from]
    : [clip.from, duration - clip.from - clip.length * clip.speed];
  const a = Math.max(start - clip.start, -Math.max(0, before) / clip.speed, -clip.start);
  const b = Math.min(end - clip.start, clip.length + Math.max(0, after) / clip.speed);
  const first = Math.min(a, clip.length - LEAST);
  const last = Math.max(b, first + LEAST);
  const next = slice(clip, first, last);
  return { ...next, fadeIn: Math.min(clip.fadeIn, next.length), fadeOut: Math.min(clip.fadeOut, next.length) };
}

/** For when a recording turns out to be longer or shorter than it seemed. Clips up to its end follow. */
export function remeasure(clip: Clip, before: number, now: number): Clip {
  const end = clip.from + clip.length * clip.speed;
  if (end < Math.min(before, now) - 0.001) return clip;
  return { ...clip, length: Math.max(LEAST, whole((now - clip.from) / clip.speed)) };
}

/** Cuts clips in two at a moment. The first half keeps its id. */
export function splitAt(clips: Clip[], at: number): Clip[] {
  return clips.flatMap((clip) => {
    const inside = at - clip.start;
    if (inside < LEAST || inside > clip.length - LEAST) return [clip];
    return [slice(clip, 0, inside), { ...slice(clip, inside, clip.length), id: newId() }];
  });
}

export const within = (clip: Clip, from: number, to: number) => clip.start >= from - CLOSE && endOf(clip) <= to + CLOSE;

/** What lies between two moments, and what does not. */
export function divide(clips: Clip[], from: number, to: number): { inside: Clip[]; outside: Clip[] } {
  const pieces = splitAt(splitAt(clips, from), to);
  return { inside: pieces.filter((clip) => within(clip, from, to)), outside: pieces.filter((clip) => !within(clip, from, to)) };
}

export const shift = (clips: Clip[], by: number, after = -Infinity) =>
  clips.map((clip) => (clip.start >= after - CLOSE ? { ...clip, start: Math.max(0, whole(clip.start + by)) } : clip));

/** Takes out a stretch. `close` pulls the rest together. */
export function cutOut(clips: Clip[], from: number, to: number, close: boolean): Clip[] {
  const { outside } = divide(clips, from, to);
  return close ? shift(outside, from - to, to) : outside;
}

/** Makes room at a moment, in the middle of a clip if need be. */
export const makeRoom = (clips: Clip[], at: number, length: number) => shift(splitAt(clips, at), length, at);

export const isFree = (clips: Clip[], from: number, to: number) => !clips.some((clip) => clip.start < to - CLOSE && endOf(clip) > from + CLOSE);

/** The track where clips fit as they are: the wanted one, or else the first one after it or before it. -1 if there is none. */
export function roomFor(tracks: Track[], clips: Clip[], wanted: number): number {
  const fits = (at: number) => at < tracks.length && clips.every((clip) => isFree(tracks[at].clips, clip.start, endOf(clip)));
  return [...tracks.keys()].map((at) => (at + wanted) % tracks.length).find(fits) ?? -1;
}

/** Changes some clips, wherever they are. */
export function mapClips(tracks: Track[], ids: Set<Id>, change: (clip: Clip, track: Track) => Clip): Track[] {
  return tracks.map((track) =>
    track.clips.some((clip) => ids.has(clip.id))
      ? { ...track, clips: track.clips.map((clip) => (ids.has(clip.id) ? change(clip, track) : clip)) }
      : track,
  );
}

/** Another speed. What comes later on the track moves along, so it neither overlaps nor gapes. */
export function withSpeed(track: Track, ids: Set<Id>, speed: (clip: Clip) => number): Track {
  let moved = 0;
  const clips = [...track.clips].sort((a, b) => a.start - b.start).map((clip) => {
    const start = Math.max(0, whole(clip.start + moved));
    if (!ids.has(clip.id)) return moved ? { ...clip, start } : clip;
    const next = Math.min(8, Math.max(0.1, speed(clip)));
    const factor = clip.speed / next;
    const length = Math.max(LEAST, whole(clip.length * factor));
    moved += length - clip.length;
    return {
      ...clip, start, length, speed: next,
      fadeIn: Math.min(clip.fadeIn, length), fadeOut: Math.min(clip.fadeOut, length),
      ...eachLine(clip, (line) => line.map(([at, value]): [number, number] => [at * factor, value])),
    };
  });
  return { ...track, clips };
}

/**
 * Finds a place for clips that were put on a track. One that reaches into its neighbour is blended
 * with it. One that would lie on top of another goes to a track with room, a new one if need be.
 */
export function settle(tracks: Track[], ids: Set<Id>, makeTrack: () => Track): Track[] {
  let result = tracks;
  for (const id of ids) {
    const at = result.findIndex((track) => track.clips.some((clip) => clip.id === id));
    if (at < 0) continue;
    const clip = result[at].clips.find((other) => other.id === id)!;
    const others = result[at].clips.filter((other) => other.id !== id);
    const crossed = others.filter((other) => clip.start < endOf(other) - CLOSE && other.start < endOf(clip) - CLOSE);
    if (!crossed.length) continue;
    const covers = crossed.some((other) => within(other, clip.start, endOf(clip)) || within(clip, other.start, endOf(other)));
    if (!covers) {
      const blended = result[at].clips.map((other) => {
        const next = { ...other };
        for (const pair of crossed) {
          const [first, second] = pair.start < clip.start ? [pair, clip] : [clip, pair];
          const overlap = endOf(first) - second.start;
          if (other.id === first.id) next.fadeOut = overlap;
          if (other.id === second.id) next.fadeIn = overlap;
        }
        return next;
      });
      result = result.with(at, { ...result[at], clips: blended });
      continue;
    }
    result = result.with(at, { ...result[at], clips: others });
    const free = result.findIndex((track, index) => index !== at && isFree(track.clips, clip.start, endOf(clip)));
    result = free >= 0 ? result.with(free, { ...result[free], clips: [...result[free].clips, clip] }) : result.toSpliced(at + 1, 0, { ...makeTrack(), clips: [clip] });
  }
  return result;
}

/** Undoes the blending of `settle` before a clip is moved away again. */
export function unblend(clips: Clip[], ids: Set<Id>): Clip[] {
  const same = (a: number, b: number) => Math.abs(a - b) < 0.001;
  return clips.map((clip) => {
    const next = { ...clip };
    for (const other of clips) {
      if (other === clip || ids.has(other.id) === ids.has(clip.id)) continue;
      const [first, second] = other.start < clip.start ? [other, clip] : [clip, other];
      const overlap = endOf(first) - second.start;
      if (overlap <= CLOSE || !same(first.fadeOut, overlap) || !same(second.fadeIn, overlap)) continue;
      if (clip === first) next.fadeOut = 0;
      else next.fadeIn = 0;
    }
    return next;
  });
}

/** Whether `next` goes on exactly where `clip` stops, and sounds the same. */
function continues(clip: Clip, next: Clip): boolean {
  const { id: a, start: b, length: c, from: d, fadeIn: e, fadeOut: f, points: g, sweep: o, bass: p, ...one } = clip;
  const { id: h, start: i, length: j, from: k, fadeIn: l, fadeOut: m, points: n, sweep: q, bass: r, ...two } = next;
  const [from, to] = clip.reverse ? [clip.from, next.from + next.length * next.speed] : [clip.from + clip.length * clip.speed, next.from];
  return Math.abs(endOf(clip) - next.start) < CLOSE && Math.abs(from - to) < CLOSE && !f && !l && JSON.stringify(one) === JSON.stringify(two);
}

/** Puts pieces that were only cut apart back together. */
export function join(clips: Clip[], ids: Set<Id>): Clip[] {
  const result: Clip[] = [];
  for (const clip of [...clips].sort((a, b) => a.start - b.start)) {
    const last = result.at(-1);
    if (!last || !ids.has(last.id) || !ids.has(clip.id) || !continues(last, clip)) {
      result.push(clip);
      continue;
    }
    const lines = eachLine(clip, (line, name) => {
      if (!last[name].length && !line.length) return line;
      const rest = LINES[name];
      const [before, after]: Line[] = [last[name].length ? last[name] : [[0, rest], [last.length, rest]], line.length ? line : [[0, rest]]];
      return [...before, ...after.map(([at, value]): [number, number] => [at + last.length, value])];
    });
    result[result.length - 1] = {
      ...last, ...lines, length: last.length + clip.length, from: clip.reverse ? clip.from : last.from, fadeOut: clip.fadeOut,
    };
  }
  return result;
}

/** A project with only some clips, moved to the start. For the clipboard and for other programs. */
export function extract(project: Project, tracks: Track[], name: string): Project {
  const used = tracks.filter((track) => track.clips.length);
  const first = Math.min(...used.flatMap((track) => track.clips.map((clip) => clip.start)));
  return { ...project, name, tracks: used.map((track) => ({ ...track, solo: false, muted: false, clips: shift(track.clips, -first) })) };
}
