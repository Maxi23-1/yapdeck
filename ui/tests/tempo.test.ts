import { expect, test } from "bun:test";
import type { Beats, Clip } from "../src/lib/api";
import * as edit from "../src/studio/edit";
import * as tempo from "../src/studio/tempo";

const beats: Beats = { bpm: 120, beats: Array.from({ length: 40 }, (_, at) => 0.25 + at / 2), downbeat: 2, key: null, confidence: 1 };
const clip = (more: Partial<Clip>): Clip => ({ ...edit.newClip({ id: "m", name: "", duration: 20 }, 0), ...more });

test("a sound is changed as little as it takes to fit", () => {
  expect(tempo.fitting(100, 110)).toBeCloseTo(1.1);
  expect(tempo.fitting(70, 140)).toBe(1);
  expect(tempo.fitting(170, 90)).toBeCloseTo(180 / 170);
});

test("tapping finds the tempo even if one tap is late", () => {
  const even = Array.from({ length: 9 }, (_, at) => at * 500 + (at % 2 ? 9 : -9));
  expect(tempo.tapped(even)).toBe(120);
  expect(tempo.tapped(even.with(4, even[4] + 160))).toBe(120);
  expect(tempo.tapped([0, 500])).toBeNull();
});

test("lines of the grid", () => {
  const pulse = { bpm: 120, start: 0.3 };
  expect(tempo.nearestLine(pulse, 1.4)).toBeCloseTo(1.3);
  expect(tempo.nearestLine(pulse, 0.01)).toBeCloseTo(0.3);
  expect(tempo.nearestLine(pulse, 4, tempo.BAR)).toBeCloseTo(4.3);
  expect(tempo.gridStep(pulse, 100)).toBe(0.5);
  expect(tempo.gridStep(pulse, 1)).toBe(64);
  expect(tempo.firstBar(120, 7.5)).toBeCloseTo(1.5);
});

test("the first bar of a clip, at any speed and backwards", () => {
  expect(tempo.firstBeatIn(clip({ from: 1 }), beats)).toBeCloseTo(0.25);
  expect(tempo.firstBeatIn(clip({ from: 1.3, speed: 2, length: 5 }), beats)).toBeCloseTo((3.25 - 1.3) / 2);
  expect(tempo.firstBeatIn(clip({ from: 0, length: 4, reverse: true }), beats)).toBeCloseTo(0.75);
  expect(tempo.firstBeatIn(clip({ from: 0.3, length: 0.6 }), beats)).toBeCloseTo(0.45);
  expect(tempo.firstBeatIn(clip({ from: 0.3, length: 0.1 }), beats)).toBeNull();
});

test("the key moves with the pitch", () => {
  expect(tempo.noteName(9, 0, "en")).toBe("A");
  expect(tempo.noteName(9, 3, "es")).toBe("Do");
  expect(tempo.noteName(0, -1, "en")).toBe("B");
});
