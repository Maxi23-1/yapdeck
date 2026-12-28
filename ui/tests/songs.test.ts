import { expect, test } from "bun:test";
import type { Clip, Media, Project, Track } from "../src/lib/api";
import * as edit from "../src/studio/edit";
import { bringIn, meetings, rows, songsOn, takeApart } from "../src/studio/dj/songs";

const clip = (id: string, media: string, start: number, length: number, more: Partial<Clip> = {}): Clip => ({
  id, name: media, media, start, length, from: 0, speed: 1, pitch: 0, reverse: false,
  gain: 1, fadeIn: 0, fadeOut: 0, points: [], sweep: [], bass: [], effects: [], ...more,
});
const track = (id: string, clips: Clip[]): Track => ({ ...edit.newTrack(0, clips), id });
const media = (id: string, part?: Media["part"]): Media => ({ id, name: id, ext: "mp3", duration: 200, ...(part && { part }) });
const project = (tracks: Track[], list: Media[]): Project => ({ id: "p", name: "", sound: null, volume: 1, effects: [], tempo: null, media: list, tracks });
const STEMS = [0, 1, 2, 3].map((part) => media(`a-part${part}`, { song: "a", part }));

test("songs in a row meet, sounds and songs far away do not", () => {
  const all = project(
    [track("1", [clip("a", "a", 0, 60), clip("b", "b", 60, 60), clip("c", "c", 123, 60), clip("d", "d", 200, 60)]), track("2", [clip("horn", "horn", 59, 2), clip("fx", "fx-riser-1", 50, 14), clip("m", "mash-1-0", 183, 80)])],
    ["a", "b", "c", "d", "horn", "fx-riser-1", "mash-1-0"].map((id) => media(id)),
  );
  const songs = songsOn(all);
  expect(songs.map((song) => song.media)).toEqual(["a", "b", "c", "d"]);
  const met = meetings(songs);
  expect(met.map((pair) => pair.map((song) => song.media))).toEqual([["a", "b"], ["b", "c"]]);
  expect(rows(met).map((row) => row.length)).toEqual([3]);
});

test("the parts and pieces of a song are one song", () => {
  const parts = STEMS.map((stem, at) => track(`t${at}`, [clip(`x${at}`, stem.id, 0, 30), clip(`y${at}`, stem.id, 30, 50, { from: 30 })]));
  const all = project([...parts, track("last", [clip("b", "b", 70, 60)])], [...STEMS, media("b")]);
  const [song, next] = songsOn(all);
  expect([song.ids.length, song.media, song.hasParts, song.end]).toEqual([8, "a", true, 80]);
  expect(meetings([song, next])).toHaveLength(1);
  // The same recording a second time is another song.
  const twice = project([track("1", [clip("one", "a", 0, 40), clip("two", "a", 40, 40)])], [media("a")]);
  expect(songsOn(twice)).toHaveLength(2);
});

test("a song that glides back to its own tempo stays one song", () => {
  const all = project([track("1", [clip("b", "b", 0, 40, { speed: 0.97 }), clip("g", "glide-1", 39.99, 15, { name: "b" }), clip("e", "b", 54.98, 60, { from: 54 })])], [media("b"), media("glide-1")]);
  const songs = songsOn(all);
  expect(songs).toHaveLength(1);
  expect([songs[0].media, songs[0].first.id, songs[0].last.id]).toEqual(["b", "b", "e"]);
});

test("a song that is taken apart is played as before, and the old project is untouched", () => {
  const song = clip("a", "a", 5, 60, { from: 3, speed: 1.02, gain: 0.8, points: [[0, 1], [60, 0.5]], sweep: [[0, 0.2]] });
  const before = project([track("1", [song, clip("b", "b", 65, 60)]), track("2", [clip("c", "c", 0, 9)])], [media("a"), media("b"), media("c")]);
  const copy = structuredClone(before);
  const parts = STEMS.map((stem) => ({ media: stem, gain: 1.5 }));
  const { project: after, ids } = takeApart(before, new Set(["a"]), parts, ["Voice", "Drums", "Bass", "Music"], () => 4);
  expect(before).toEqual(copy);
  expect(after.tracks.map((item) => item.name)).toEqual(["", "Voice", "Drums", "Bass", "Music", ""]);
  expect(after.tracks[0].clips.map((item) => item.id)).toEqual(["b"]);
  expect(after.tracks.at(-1)).toBe(before.tracks[1]);
  const pieces = after.tracks.slice(1, 5).flatMap((item) => item.clips);
  expect(pieces.map((piece) => piece.id)).toEqual([...ids]);
  for (const [at, piece] of pieces.entries()) {
    expect(piece.gain).toBeCloseTo(1.2);
    expect({ ...piece, id: "a", media: "a", gain: 0.8 }).toEqual(song);
    expect(piece.media).toBe(STEMS[at].id);
  }
  expect(after.media).toHaveLength(7);
});

test("a mashup comes in after what is there and changes none of it", () => {
  const here = project([track("1", [clip("a", "a", 0, 60)]), track("empty", [])], [media("a")]);
  const made = { ...project([track("1", [clip("a", "mash-1-0", 2, 30)])], [media("mash-1-0")]), volume: 0.5, tempo: { bpm: 120, start: 0 } };
  const { project: both, ids } = bringIn(here, made, 61);
  expect(both.tracks.slice(0, 2)).toEqual(here.tracks);
  const [piece] = both.tracks[2].clips;
  expect([piece.start, both.tracks[2].volume, both.tempo]).toEqual([63, 0.5, null]);
  expect([...ids]).toEqual([piece.id]);
  expect(piece.id).not.toBe("a");
  expect(new Set(both.tracks.map((item) => item.id)).size).toBe(3);
  expect(bringIn(project([track("1", [])], []), made, 0).project.tempo).toEqual({ bpm: 120, start: 0 });
});

test("filter and bass lines are cut, stretched and joined like the volume", () => {
  const lines = { points: [[0, 1], [4, 0]], sweep: [[0, 0], [4, 0.8]], bass: [[2, 1], [2.5, 0]] } satisfies Partial<Clip>;
  const whole = clip("a", "a", 0, 4, lines);
  const pieces = edit.splitAt([whole], 1);
  expect(edit.lineAt(pieces[1].points, 0, 1)).toBeCloseTo(0.75);
  expect(edit.lineAt(pieces[1].sweep, 0, 0)).toBeCloseTo(0.2);
  expect(edit.lineAt(pieces[1].bass, 0.5, 1)).toBeCloseTo(1);
  expect(edit.lineAt(pieces[1].bass, 2, 1)).toBeCloseTo(0);
  const slower = edit.withSpeed(track("1", [whole]), new Set(["a"]), () => 0.5).clips[0];
  expect(slower.bass).toEqual([[4, 1], [5, 0]]);
  const [joined] = edit.join(pieces, new Set(pieces.map((piece) => piece.id)));
  for (const at of [0, 0.5, 1, 2.2, 3, 4]) for (const line of ["points", "sweep", "bass"] as const) expect(edit.lineAt(joined[line], at, edit.LINES[line])).toBeCloseTo(edit.lineAt(whole[line], at, edit.LINES[line]));
});
