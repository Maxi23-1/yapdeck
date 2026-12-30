// Which part of the project is on screen, and how it moves from one part to another.

import { animate, isStill } from "./frames";

/** Milliseconds in which most of a movement is over. */
const EASE = 65;
/** The same for the way that is left after letting go. */
const COAST = 300;
const CLOSEST = 24000;
/** Where the cursor stays on screen while the picture moves along with it. */
const FOLLOW = 0.72;

export class View {
  /** First second on screen, pixels for each second, and size of the lanes. */
  from = $state(0);
  scale = $state(60);
  width = $state(800);
  height = $state(300);
  /** Everything was on screen when somebody last looked at it, so it stays that way. */
  whole = $state(true);

  /** Where the movement that is going on ends. */
  #goal: { from: number; scale: number } | null = null;
  #halt: (() => void) | null = null;
  /** Somebody moved away from the cursor on purpose. */
  #away = false;
  /** Seconds that the project takes. */
  #length: () => number;

  constructor(length: () => number) {
    this.#length = length;
  }

  get seen() {
    return this.width / this.scale;
  }

  get least() {
    return this.width / Math.max(4, this.#length() * 1.5 + 4);
  }

  #within(from: number, scale: number) {
    const last = this.#length() - (this.width / scale) * 0.4;
    return Math.min(Math.max(0, from), Math.max(0, last));
  }

  #set(from: number, scale: number) {
    [this.from, this.scale] = [this.#within(from, scale), scale];
  }

  stop() {
    this.#halt?.();
    this.#halt = this.#goal = null;
  }

  #run(move: (passed: number) => boolean) {
    this.stop();
    const halt = animate((passed) => {
      if (this.#halt !== halt) return false;
      const goes = move(passed);
      if (!goes) this.#halt = this.#goal = null;
      return goes;
    });
    this.#halt = halt;
  }

  /** Moves smoothly. A new goal on the way is fine. */
  glide(to: number, scale = this.scale) {
    const from = this.#within(to, scale);
    if (isStill()) {
      this.stop();
      return this.#set(from, scale);
    }
    const [from0, scale0] = [this.from, this.scale];
    // Zooming keeps one point of the screen where it is. This is the one that leads there.
    const zooms = Math.abs(scale / scale0 - 1) > 1e-3;
    const moment = zooms ? (from0 * scale0 - from * scale) / (scale0 - scale) : 0;
    const x = (moment - from0) * scale0;
    let left = 1;
    this.#run((passed) => {
      left *= Math.exp(-passed / EASE);
      if (left < 0.004) {
        [this.from, this.scale] = [from, scale];
        return false;
      }
      if (zooms) {
        this.scale = scale0 * (scale / scale0) ** (1 - left);
        this.from = Math.max(0, moment - x / this.scale);
      } else this.from = from0 + (from - from0) * (1 - left);
      return true;
    });
    this.#goal = { from, scale };
  }

  /** Everything on screen, with some room to add more. */
  fit(smooth = false) {
    this.whole = true;
    const scale = this.width / Math.max(2, this.#length() * 1.06);
    if (smooth) return this.glide(0, scale);
    this.stop();
    [this.from, this.scale] = [0, scale];
  }

  /** Zooms by a factor and keeps the moment at `x` where it is. */
  zoom(by: number, x: number, smooth = true) {
    this.whole = false;
    const base = smooth ? (this.#goal?.scale ?? this.scale) : this.scale;
    const scale = Math.min(CLOSEST, Math.max(this.least, base * by));
    const anchor = x >= 0 && x <= this.width ? x : this.width / 2;
    const from = this.from + anchor / this.scale - anchor / scale;
    if (smooth) return this.glide(from, scale);
    this.stop();
    this.#set(from, scale);
  }

  /** Moves by pixels, the way a hand does. */
  push(pixels: number, smooth = false) {
    this.whole = false;
    this.#away = true;
    if (smooth) return this.glide((this.#goal?.from ?? this.from) + pixels / this.scale, this.#goal?.scale);
    this.stop();
    this.#set(this.from + pixels / this.scale, this.scale);
  }

  scroll(to: number) {
    this.whole = false;
    this.#away = true;
    this.stop();
    this.#set(to, this.scale);
  }

  /** Carries on for a moment after it was let go, at first with `speed` pixels in a millisecond. */
  coast(speed: number) {
    if (Math.abs(speed) < 0.15 || isStill()) return;
    this.#run((passed) => {
      const before = this.from;
      this.#set(this.from + (speed * passed) / this.scale, this.scale);
      speed *= Math.exp(-passed / COAST);
      return Math.abs(speed) > 0.02 && this.from !== before;
    });
  }

  /** Brings a stretch into view if it is not. */
  show(from: number, to = from) {
    if (from >= this.from && to <= this.from + this.seen) return;
    const scale = to - from > this.seen ? Math.max(this.least, this.width / ((to - from) * 1.15)) : this.scale;
    this.glide(from - (this.width / scale) * 0.1, scale);
  }

  /** Somebody wants to see the cursor again. */
  attend() {
    this.#away = false;
  }

  /** The cursor went back to where it began. */
  back(at: number) {
    if (!this.#away) this.show(at);
  }

  /** Keeps a cursor that moves by itself on screen until it gets to `end`, unless somebody is looking at another part. */
  follow(at: number, passed: number, end = Infinity) {
    const x = (at - this.from) * this.scale;
    const visible = x >= 0 && x <= this.width;
    if (visible && x < this.width * FOLLOW) this.#away = false;
    if (this.#away || this.#halt) return;
    // It started over, or was put somewhere else.
    if (x < 0) return this.glide(at - this.seen * 0.1);
    // All that is still to come is on screen already.
    if (visible && end <= this.from + this.seen) return;
    const over = x - this.width * FOLLOW;
    if (over <= 0) return;
    // It gets there smoothly, and then goes at the speed of the cursor.
    const part = isStill() ? 1 : 1 - Math.exp(-passed / EASE);
    this.#set(this.from + Math.max((over * part) / this.scale, 0), this.scale);
  }
}
