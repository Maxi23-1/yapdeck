import { expect, test } from "bun:test";
import type { Clip, Track } from "../src/lib/api";
import * as edit from "../src/studio/edit";

const clip = (id: string, start: number, length: number, more: Partial<Clip> = {}): Clip => ({
  id, name: id, media: "m", start, length, from: 0, speed: 1, pitch: 0, reverse: false,
  gain: 1, fadeIn: 0, fadeOut: 0, points: [], sweep: [], bass: [], effects: [], ...more,
});
const track = (id: string, clips: Clip[]): Track => ({ ...edit.newTrack(0, clips), id });
const places = (clips: Clip[]) => clips.map((item) => [item.start, item.length, item.from]);

test("halves of a cut play what the whole did", () => {
  const plain = edit.splitAt([clip("a", 1, 4, { from: 2, speed: 2, fadeIn: 1, fadeOut: 1 })], 2);
  expect(places(plain)).toEqual([[1, 1, 2], [2, 3, 4]]);
  expect([plain[0].fadeIn, plain[0].fadeOut, plain[1].fadeIn, plain[1].fadeOut]).toEqual([1, 0, 0, 1]);
  expect(plain[0].id).toBe("a");
  const backwards = edit.splitAt([clip("a", 0, 4, { reverse: true })], 1);
  expect(places(backwards)).toEqual([[0, 1, 3], [1, 3, 0]]);
  expect(edit.sourceAt(backwards[0], 0)).toBe(4);
  expect(edit.splitAt([clip("a", 0, 1)], 1)).toHaveLength(1);
});

test("cut pieces can be joined again", () => {
  for (const more of [{}, { reverse: true, speed: 2 }, { fadeIn: 0.5, fadeOut: 0.5 }]) {
    const one = clip("a", 0, 4, more);
    const pieces = edit.splitAt([one], 1.5);
    expect(edit.join(pieces, new Set(pieces.map((piece) => piece.id)))).toEqual([one]);
    expect(edit.join(pieces, new Set(["a"]))).toHaveLength(2);
  }
  const louder = edit.splitAt([clip("a", 0, 4)], 1).map((piece, at) => ({ ...piece, gain: at + 1 }));
  expect(edit.join(louder, new Set(louder.map((piece) => piece.id)))).toHaveLength(2);
});

test("cutting out a stretch closes the gap or leaves it", () => {
  const clips = [clip("a", 0, 4), clip("b", 5, 2)];
  expect(places(edit.cutOut(clips, 1, 2, true))).toEqual([[0, 1, 0], [1, 2, 2], [4, 2, 0]]);
  expect(places(edit.cutOut(clips, 1, 2, false))).toEqual([[0, 1, 0], [2, 2, 2], [5, 2, 0]]);
  expect(edit.cutOut(clips, 0, 10, true)).toEqual([]);
});

test("the volume line survives a cut", () => {
  const [left, right] = edit.splitAt([clip("a", 0, 4, { points: [[0, 0], [4, 1]] })], 1);
  expect(left.points).toEqual([[0, 0], [1, 0.25]]);
  expect(right.points).toEqual([[0, 0.25], [3, 1]]);
});

test("edges stop where the recording ends", () => {
  const cut = clip("a", 5, 2, { from: 1 });
  expect(places([edit.trim(cut, 0, 7, 4)])).toEqual([[4, 3, 0]]);
  expect(places([edit.trim(cut, 5, 99, 4)])).toEqual([[5, 3, 1]]);
  expect(edit.trim(cut, 5, 1, 4).length).toBeCloseTo(edit.LEAST);
  const reversed = { ...cut, reverse: true };
  expect(places([edit.trim(reversed, 0, 7, 4)])).toEqual([[4, 3, 1]]);
  expect(places([edit.trim(reversed, 5, 99, 4)])).toEqual([[5, 3, 0]]);
});

test("another speed moves what comes later", () => {
  const changed = edit.withSpeed(track("t", [clip("a", 0, 4), clip("b", 4, 1), clip("c", 6, 1)]), new Set(["a"]), () => 2);
  expect(places(changed.clips)).toEqual([[0, 2, 0], [2, 1, 0], [4, 1, 0]]);
});

test("clips blend with a neighbour and move away from under another", () => {
  const make = () => track("new", []);
  const blended = edit.settle([track("t", [clip("a", 0, 4), clip("b", 3, 4)])], new Set(["b"]), make);
  expect(blended).toHaveLength(1);
  expect(blended[0].clips.map((item) => [item.fadeIn, item.fadeOut])).toEqual([[0, 1], [1, 0]]);
  expect(edit.unblend(blended[0].clips, new Set(["b"])).map((item) => [item.fadeIn, item.fadeOut])).toEqual([[0, 0], [0, 0]]);

  const covered = edit.settle([track("t", [clip("a", 0, 4), clip("b", 1, 1)])], new Set(["b"]), make);
  expect(covered.map((item) => item.clips.map((one) => one.id))).toEqual([["a"], ["b"]]);
  const roomy = edit.settle([track("t", [clip("a", 0, 4), clip("b", 1, 1)]), track("u", [])], new Set(["b"]), make);
  expect(roomy).toHaveLength(2);
});

test("room is made in the middle of a clip", () => {
  expect(places(edit.makeRoom([clip("a", 0, 4), clip("b", 4, 1)], 1, 2))).toEqual([[0, 1, 0], [3, 3, 1], [6, 1, 0]]);
});

test("clips follow when a recording turns out to have another length", () => {
  const whole = clip("a", 0, 5, { speed: 2 });
  expect(edit.remeasure(whole, 10, 9).length).toBe(4.5);
  expect(edit.remeasure(whole, 10, 11).length).toBe(5.5);
  const part = clip("b", 0, 2, { from: 1 });
  expect(edit.remeasure(part, 10, 9)).toBe(part);
  expect(edit.remeasure(part, 10, 2.5).length).toBe(1.5);
});

test("something pasted finds a track with room, and nothing has to move for it", () => {
  const tracks = [track("a", [clip("song", 0, 60)]), track("b", [clip("horn", 0, 5)]), track("c", [])];
  expect(edit.roomFor(tracks, [clip("new", 20, 4)], 0)).toBe(1);
  expect(edit.roomFor(tracks, [clip("new", 20, 4)], 2)).toBe(2);
  expect(edit.roomFor(tracks, [clip("new", 2, 4)], 1)).toBe(2);
  expect(edit.roomFor(tracks, [clip("new", 60, 4)], 0)).toBe(0);
  expect(edit.roomFor(tracks.slice(0, 1), [clip("new", 20, 4)], 0)).toBe(-1);
});
