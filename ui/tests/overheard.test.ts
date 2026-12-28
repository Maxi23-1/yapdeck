import { expect, test } from "bun:test";
import type { Playing } from "../src/lib/api";
import { Listener } from "../src/studio/overheard";

const item = (position: number, more: Partial<Playing> = {}): Playing => ({ id: 1, sound: "horn", position, duration: 2, paused: false, looping: false, ...more });
const round = (list: ReturnType<Listener["finish"]>) => list.map(({ sound, since, from, length, cut }) => [sound, Math.round(since), +from.toFixed(2), +length.toFixed(2), cut]);

test("a sound is where it began, however late the reports are", () => {
  const listener = new Listener();
  // It began at 1000. The first report is 60 ms late.
  listener.hear([item(0)], 1060);
  listener.hear([item(0.2)], 1200);
  listener.hear([item(1.5)], 2530);
  listener.hear([], 3040);
  expect(round(listener.finish(9000))).toEqual([["horn", 1000, 0, 2, false]]);
});

test("one that is stopped, or goes on past the end, is as long as it was heard", () => {
  const listener = new Listener();
  listener.hear([item(0)], 0);
  listener.hear([item(0.5), item(0, { id: 2, sound: "bonk", duration: 60 })], 500);
  listener.hear([item(0.5, { id: 2, sound: "bonk", duration: 60 })], 1000);
  expect(round(listener.finish(4500))).toEqual([["horn", 0, 0, 1, true], ["bonk", 500, 0, 4, true]]);
});

test("pauses, jumps and further rounds make pieces of their own", () => {
  const paused = new Listener();
  paused.hear([item(0)], 0);
  paused.hear([item(0.5, { paused: true })], 500);
  paused.hear([item(0.5)], 3000);
  paused.hear([], 4500);
  expect(round(paused.finish(5000))).toEqual([["horn", 0, 0, 0.5, true], ["horn", 3000, 0.5, 1.5, false]]);
  const looped = new Listener();
  for (let ms = 0; ms <= 4900; ms += 100) looped.hear([item((ms / 1000) % 2, { looping: true })], ms);
  expect(round(looped.finish(5000))).toEqual([["horn", 0, 0, 2, false], ["horn", 2000, 0, 2, false], ["horn", 4000, 0, 1, true]]);
});

test("a sound that played before counts from where it was", () => {
  const listener = new Listener();
  listener.hear([item(1.2)], 100);
  listener.hear([], 900);
  expect(round(listener.finish(5000))).toEqual([["horn", 100, 1.2, 0.8, false]]);
});
