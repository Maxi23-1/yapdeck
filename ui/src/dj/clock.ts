// Where a song is right now. Runs on between two reports, so that the wave moves smoothly. While a hand
// holds the record nobody is asked: it is where the hand has put it.

import type { Id } from "../lib/api";
import type { DeckState } from "./api";

type Report = Pick<DeckState, "at" | "speed" | "playing" | "touched" | "looped" | "track">;

/** Reports that were on their way when the hand let go are too old for this long, in milliseconds. */
const STALE = 90;
/** How long the picture takes to meet the sound again, in milliseconds. */
const MEET = 70;

export class Clock {
  #at = 0;
  #speed = 0;
  #time = 0;
  #looped: [number, number] | null = null;
  #track: Id | null = null;
  #held = false;
  /** A thrown record, on its way to this speed. */
  #motor: number | null = null;
  #free = 0;
  /** What the picture is still off by, and since when. It fades away. */
  #off = 0;
  #since = 0;

  get held() {
    return this.#held;
  }

  /** Still moves by itself, so it has to be drawn. */
  busy(time = performance.now()) {
    return this.#held || this.#motor !== null || this.#speed !== 0 || Math.abs(this.#left(time)) > 0.0005;
  }

  follow({ at, speed, playing, touched, looped, track }: Report, late: number, time: number) {
    const same = track === this.#track;
    if (same && (this.#held || time < this.#free)) return;
    const moving = playing || touched;
    const heard = at - (moving ? late * speed : 0);
    const expected = this.#run(time);
    const off = heard - expected;
    // Reports arrive a little early or late. A real jump is larger than that.
    const thrown = this.#motor !== null;
    const smooth = same && moving && !touched && !thrown && Math.abs(off) < 0.06;
    if (!same) [this.#held, this.#off] = [false, 0];
    else if (thrown) this.#glide(expected - heard, time);
    this.#at = smooth ? expected + off * 0.12 : heard;
    this.#speed = moving ? speed : 0;
    this.#time = time;
    this.#looped = looped;
    this.#track = track;
    this.#motor = null;
  }

  now(time = performance.now()): number {
    return this.#held ? this.#at : this.#run(time) + this.#left(time);
  }

  // The hand

  hold(time = performance.now()) {
    this.#at = this.now(time);
    this.#held = true;
    this.#motor = null;
    this.#off = 0;
    this.#speed = 0;
  }

  drag(seconds: number) {
    if (this.#held) this.#at += seconds;
  }

  /** Goes on where the song would have been without the hand. */
  slip(ghost: number, speed: number, time = performance.now()) {
    const from = this.#at;
    this.#release(ghost, speed, time);
    this.#glide(from - ghost, time);
  }

  /** Flies on with the speed of the hand, and comes back to that of the motor. */
  throw(speed: number, motor: number, time = performance.now()) {
    this.#release(this.#at, speed, time);
    this.#motor = motor;
  }

  #release(at: number, speed: number, time: number) {
    this.#held = false;
    this.#at = at;
    this.#speed = speed;
    this.#time = time;
    this.#looped = null;
    this.#free = time + STALE;
  }

  #glide(off: number, time: number) {
    this.#off = off;
    this.#since = time;
  }

  #left(time: number) {
    return this.#off * Math.exp(-Math.max(0, time - this.#since) / MEET);
  }

  #run(time: number): number {
    if (this.#motor !== null) this.#slide(time);
    const at = this.#at + (this.#speed * (time - this.#time)) / 1000;
    const loop = this.#looped;
    if (!loop || at < loop[1] || this.#at >= loop[1]) return at;
    return loop[0] + ((at - loop[0]) % (loop[1] - loop[0]));
  }

  /** The way the record itself slows down. See `Grip::Sliding` in `crates/dj/src/deck.rs`. */
  #slide(time: number) {
    const STEP = 4;
    while (this.#time + STEP <= time) {
      const gap = this.#motor! - this.#speed;
      if (Math.abs(gap) < 0.004) this.#speed = this.#motor!;
      else this.#speed += gap * (1 - Math.exp(-STEP / 1000 / (0.035 + 0.045 * Math.min(9, Math.abs(gap)))));
      this.#at += (this.#speed * STEP) / 1000;
      this.#time += STEP;
    }
    if (this.#speed === this.#motor) this.#motor = null;
  }
}
