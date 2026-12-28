import { expect, test } from "bun:test";
import type { DeckState, DjSong, Side } from "../src/dj/api";
import { Clock } from "../src/dj/clock";
import { Countdown, rounded } from "../src/dj/countdown";
import { Hand, turned } from "../src/dj/hand";
import { looksFor } from "../src/dj/looks";
import { front, freeSide, nextDeck } from "../src/dj/rules";
import presets from "../../crates/dsp/presets/clips.json";

const report = (at: number, more: Partial<DeckState> = {}) => ({ at, speed: 1, playing: true, touched: false, looped: null, track: "a", ...more }) as DeckState;

test("the song runs on between two reports, without jumping when one is late", () => {
  const clock = new Clock();
  clock.follow(report(10), 0, 1000);
  expect(clock.now(1500)).toBeCloseTo(10.5);
  clock.follow(report(10.52), 0, 1500);
  expect(clock.now(1500)).toBeCloseTo(10.5, 1);
  clock.follow(report(60), 0, 1600);
  expect(clock.now(1600)).toBeCloseTo(60);
});

test("a held record is where the hand has put it, whatever is reported", () => {
  const clock = new Clock();
  clock.follow(report(10), 0, 0);
  clock.hold(1000);
  clock.follow(report(11.3, { touched: true, speed: 4 }), 0, 1010);
  expect(clock.now(1200)).toBeCloseTo(11);
  clock.drag(-0.25);
  expect(clock.now(1300)).toBeCloseTo(10.75);
  // What was asked for before the hand let go is too old.
  clock.slip(11.5, 1, 1500);
  clock.follow(report(10.75, { touched: true, speed: 0 }), 0, 1520);
  expect(clock.now(1500)).toBeCloseTo(10.75);
  expect(clock.now(2500)).toBeCloseTo(12.5);
});

test("a thrown record flies on and comes back to its own speed", () => {
  const clock = new Clock();
  clock.follow(report(100), 0, 0);
  clock.hold(0);
  clock.throw(-8, 1, 0);
  const lowest = clock.now(200);
  expect(lowest).toBeLessThan(99.4);
  const [a, b] = [clock.now(4000), clock.now(5000)];
  expect(b - a).toBeCloseTo(1, 2);
  // Without a motor it stops.
  clock.hold(5000);
  clock.throw(5, 0, 5000);
  clock.now(9000);
  expect(clock.now(9500)).toBeCloseTo(clock.now(9000), 3);
  expect(clock.busy(9500)).toBe(false);
});

test("only the last moment decides how fast it was thrown", () => {
  const speeds: number[] = [];
  let sum = 0;
  const record = { hold() {}, drag: (by: number) => void (sum += by), letGo: (speed: number) => void speeds.push(speed) };
  const still = new Hand(record);
  still.move(5, 0);
  still.release(500);
  const thrown = new Hand(record);
  for (let time = 10; time <= 100; time += 10) thrown.move(0.05, time);
  thrown.release(100);
  expect(sum).toBeCloseTo(5.5);
  expect(speeds[0]).toBe(0);
  expect(speeds[1]).toBeCloseTo(5, 0);
});

test("the disc turns with the hand, all the way round and near the middle", () => {
  const at = (degrees: number, radius = 60): [number, number] => [radius * Math.cos((degrees * Math.PI) / 180), radius * Math.sin((degrees * Math.PI) / 180)];
  expect(turned(at(10), at(25), 70)).toBeCloseTo(15);
  expect(turned(at(175), at(-175), 70)).toBeCloseTo(10);
  expect(turned(at(5), at(-20, 90), 70)).toBeCloseTo(-25);
  // Crossing the middle does not throw it around.
  expect(Math.abs(turned([2, 0], [-2, 1], 70))).toBeLessThan(5);
});

test("the time that is left never goes up", () => {
  const countdown = new Countdown();
  countdown.start();
  expect(countdown.at(0)).toBeNull();
  let last = Infinity;
  const guesses = [60, 75, 40, 90, 30, 55, 20, 12, 25, 6, 3];
  guesses.forEach((guess, at) => {
    countdown.report(guess, at * 5000);
    for (let time = at * 5000; time < (at + 1) * 5000; time += 500) {
      const now = countdown.at(time)!;
      expect(now).toBeLessThanOrEqual(last);
      expect(last === Infinity || last - now < 2).toBe(true);
      last = now;
    }
  });
  expect(last).toBeLessThan(5);
  expect([200, 100, 95, 43, 12, 4].map((seconds) => rounded(seconds))).toEqual([
    { unit: "minutes", count: 4 }, { unit: "minutes", count: 2 }, { unit: "seconds", count: 100 }, { unit: "seconds", count: 50 }, { unit: "seconds", count: 15 }, { unit: "soon", count: 0 },
  ]);
});

const deck = (track: string | null, playing = false) => ({ track, playing, volume: 1, bpm: 120, tempo: 1, semitones: 0 }) as DeckState;
const table = (decks: DeckState[], fader = 0, count: 2 | 4 = 4) => ({ decks: decks as [DeckState, DeckState, DeckState, DeckState], fader, count });
const song = (id: string, bpm: number) => ({ id, bpm, key: null }) as DjSong;

test("which deck is heard, is free and comes next", () => {
  const four = table([deck("a", true), deck("b"), deck("c"), deck(null)]);
  expect(front(four)).toBe(0);
  expect(front({ ...four, decks: [deck("a", true), deck("b", true), deck("c"), deck(null)], fader: 1 })).toBe(1);
  expect(freeSide(four)).toBe(3);
  expect(freeSide({ ...four, count: 2 })).toBe(1);
  expect(freeSide(table([deck("a", true), deck("b", true), deck(null), deck(null)], 0, 2))).toBeNull();

  const songs = [song("a", 120), song("b", 170), song("c", 121), undefined];
  expect(nextDeck(four, null, [song("a", 120), song("b", 121), song("c", 121), undefined])).toBe(1);
  expect(nextDeck(four, 2, songs)).toBe(2);
  // Chosen, but empty by now.
  expect(nextDeck(four, 3, songs)).toBe(nextDeck(four, null, songs) as Side);
  expect(nextDeck(table([deck("a", true), deck(null), deck(null), deck(null)]), null, [])).toBeNull();
});

test("looks for songs leave out what a running song cannot do", () => {
  const ids = looksFor(presets as never).map((look) => look.id);
  expect(ids.slice(0, 4)).toEqual(["nightcore", "slowed-reverb", "underwater", "demon"]);
  expect(ids).not.toContain("reverse");
  expect(ids).not.toContain("make-it-opera");
});
