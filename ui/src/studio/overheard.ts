// Which sounds of the library were played while somebody recorded, and when. They go next to the
// recording as pieces of their own, in full quality.

import type { Id, Playing } from "../lib/api";

export interface Overheard {
  sound: Id;
  /** When it was at `from`, in milliseconds of the window's clock. */
  since: number;
  /** Seconds. */
  from: number;
  length: number;
  /** It was stopped before its end. */
  cut: boolean;
}

interface Open {
  id: number;
  sound: Id;
  since: number;
  from: number;
  /** Where it was heard of last, in seconds. */
  last: number;
  duration: number;
}

/** A jump by more than this is one that somebody made, or the start of another round. */
const JUMP = 0.25;
/** Shorter ones were never really there. */
const LEAST = 0.03;

export class Listener {
  #open: Open[] = [];
  #done: Overheard[] = [];

  /** `now` in milliseconds. To be called with every report. */
  hear(playing: Playing[], now: number) {
    const still = new Set<number>();
    for (const item of playing) {
      if (item.paused) continue;
      still.add(item.id);
      const known = this.#open.find((open) => open.id === item.id);
      if (known && Math.abs(known.from + (now - known.since) / 1000 - item.position) < JUMP) {
        known.last = item.position;
        // A report can be late but never early, so the earliest is right.
        known.since = Math.min(known.since, now - (item.position - known.from) * 1000);
        continue;
      }
      // Another round begins where the last one ended.
      if (known) this.#close(known, known.last > known.duration - JUMP * 2 ? Infinity : now);
      this.#open.push({ id: item.id, sound: item.sound, since: now, from: item.position, last: item.position, duration: item.duration });
    }
    for (const open of this.#open.filter((open) => !still.has(open.id))) this.#close(open, now);
  }

  finish(now: number): Overheard[] {
    for (const open of [...this.#open]) this.#close(open, now);
    return this.#done;
  }

  #close(open: Open, now: number) {
    this.#open = this.#open.filter((other) => other !== open);
    const { sound, since, from, duration } = open;
    const whole = duration > 0 ? duration - from : Infinity;
    const heard = (now - since) / 1000;
    const cut = heard < whole - JUMP;
    const length = cut ? heard : whole;
    if (length >= LEAST && Number.isFinite(length)) this.#done.push({ sound, since, from, length, cut });
  }
}
