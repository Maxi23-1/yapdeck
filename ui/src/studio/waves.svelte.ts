// Peaks of the recordings, for drawing them. Overviews come once for each recording. Closer looks
// come in tiles while somebody looks.

import type { Id } from "../lib/api";
import { call } from "../lib/bridge";

/** Samples behind one step of an overview. */
const STEP = 256;
const RATE = 48000;
/** Steps a second of an overview. For more there is the close look. */
export const FINEST = RATE / STEP;
/** Steps in a tile of the close look. */
const TILE = 1024;
const MOST_TILES = 96;

export interface Peaks {
  /** Lowest, highest and average for each step, -1 to 1. */
  low: Float32Array;
  high: Float32Array;
  level: Float32Array;
  /** Steps in a second. */
  rate: number;
}

class Waves {
  /** Goes up when there is something new to draw. */
  version = $state(0);
  #overviews = new Map<Id, Peaks[] | "coming" | "failed">();
  /** Recordings that are being decoded, whose overview is not the last word. */
  #growing = new Set<Id>();
  #tiles = new Map<string, Peaks | "coming">();

  /** From fine to coarse, or null while they are on their way. */
  #levels(media: Id): Peaks[] | null {
    const known = this.#overviews.get(media);
    if (Array.isArray(known)) return known;
    if (!known) {
      this.#overviews.set(media, "coming");
      this.#fetch(media);
    }
    return null;
  }

  async #fetch(media: Id) {
    try {
      this.#overviews.set(media, pyramid(new Int8Array(await call("studio_overview", { media }))));
      this.version++;
    } catch {
      // Decoding has not begun. `arrived` asks again.
      if (!Array.isArray(this.#overviews.get(media))) this.#overviews.set(media, "failed");
    }
  }

  /** There is more of a recording, or all of it. */
  arrived(media: Id, complete: boolean) {
    const known = this.#overviews.get(media);
    if (complete && Array.isArray(known) && !this.#growing.delete(media)) return;
    if (!complete) this.#growing.add(media);
    // What is drawn already stays until there is something better.
    if (known) this.#fetch(media);
  }

  /** Seconds that can be drawn, or none if that is not known yet. */
  known(media: Id): number {
    const peaks = this.#levels(media)?.[0];
    return peaks ? peaks.low.length / peaks.rate : 0;
  }

  /** The finest peaks worth drawing at `scale` steps a second. */
  overview(media: Id, scale: number): Peaks | null {
    const levels = this.#levels(media);
    if (!levels) return null;
    let best = levels[0];
    for (const level of levels) if (level.rate >= scale * 1.5) best = level;
    return best;
  }

  /** Loudest step in a stretch, 0 to 1. */
  loudest(media: Id, from: number, to: number): number {
    const peaks = this.#levels(media)?.[0];
    if (!peaks) return 1;
    let most = 0;
    for (let at = Math.floor(from * peaks.rate); at < Math.min(peaks.high.length, to * peaks.rate); at++) most = Math.max(most, peaks.high[at], -peaks.low[at]);
    return most;
  }

  /**
   * The tile of the close look that covers a moment, with where it starts, or null while it is on
   * its way or when the overview is good enough.
   */
  detail(media: Id, at: number, scale: number): { peaks: Peaks; from: number; to: number } | null {
    if (scale <= FINEST) return null;
    const size = 2 ** Math.max(0, Math.floor(Math.log2(RATE / scale)));
    const seconds = (TILE * size) / RATE;
    const index = Math.floor(at / seconds);
    const [from, to] = [index * seconds, (index + 1) * seconds];
    const key = `${media}/${size}/${index}`;
    const known = this.#tiles.get(key);
    if (known === "coming") return null;
    if (known) return { peaks: known, from, to };
    if (index < 0 || !Array.isArray(this.#overviews.get(media))) return null;
    this.#tiles.set(key, "coming");
    call("studio_detail", { media, from, to, count: TILE }).then(
      (bytes) => {
        this.#tiles.set(key, close(new Int16Array(bytes), RATE / size));
        for (const old of this.#tiles.keys()) {
          if (this.#tiles.size <= MOST_TILES) break;
          this.#tiles.delete(old);
        }
        this.version++;
      },
      () => this.#tiles.delete(key),
    );
    return null;
  }

  forget() {
    this.#overviews.clear();
    this.#growing.clear();
    this.#tiles.clear();
  }
}

function pyramid(bytes: Int8Array): Peaks[] {
  const count = Math.floor(bytes.length / 3);
  let peaks: Peaks = { low: new Float32Array(count), high: new Float32Array(count), level: new Float32Array(count), rate: FINEST };
  for (let at = 0; at < count; at++) {
    peaks.low[at] = bytes[at * 3] / 127;
    peaks.high[at] = bytes[at * 3 + 1] / 127;
    peaks.level[at] = (bytes[at * 3 + 2] & 255) / 255;
  }
  const levels = [peaks];
  while (peaks.low.length > 512) {
    peaks = coarser(peaks);
    levels.push(peaks);
  }
  return levels;
}

function coarser(fine: Peaks): Peaks {
  const count = Math.ceil(fine.low.length / 2);
  const next: Peaks = { low: new Float32Array(count), high: new Float32Array(count), level: new Float32Array(count), rate: fine.rate / 2 };
  for (let at = 0; at < count; at++) {
    const [a, b] = [at * 2, Math.min(at * 2 + 1, fine.low.length - 1)];
    next.low[at] = Math.min(fine.low[a], fine.low[b]);
    next.high[at] = Math.max(fine.high[a], fine.high[b]);
    next.level[at] = Math.sqrt((fine.level[a] ** 2 + fine.level[b] ** 2) / 2);
  }
  return next;
}

function close(pairs: Int16Array, rate: number): Peaks {
  const count = pairs.length / 2;
  const peaks: Peaks = { low: new Float32Array(count), high: new Float32Array(count), level: new Float32Array(count), rate };
  for (let at = 0; at < count; at++) {
    peaks.low[at] = pairs[at * 2] / 32767;
    peaks.high[at] = pairs[at * 2 + 1] / 32767;
  }
  return peaks;
}

export const waves = new Waves();
