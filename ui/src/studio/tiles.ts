// Waveforms as pictures that are painted once and then only put in place. Scrolling moves them and
// zooming stretches them, which is next to no work however many clips there are.

import type { Id } from "../lib/api";
import { FINEST, waves } from "./waves.svelte";

/** Pixels across a tile. */
const WIDE = 512;
/** Steps of the scale for which tiles are made, per doubling. In between they are stretched. */
const STEPS = 4;
/** Bytes that all of them may take up. */
const MOST = 96 * 2 ** 20;
/** Milliseconds that may be spent on new ones in one frame. */
const BUDGET = 7;
/** The colour that waves are drawn in, on top of the colour of the clip. */
const INK = [23, 19, 15];
/** Opacity of how far the wave reaches, of the average in it, and of a close look, 0 to 255. */
const [REACH, CORE, CLOSE] = [128, 206, 209];

interface Tile {
  picture: ImageBitmap;
  bytes: number;
  /** Seconds of the recording that were known when it was painted. */
  known: number;
  /** What it was painted from was as good as it gets. Otherwise, the state of the waves back then. */
  final: boolean;
  version: number;
}

class Tiles {
  /** The ones used last are at the end. */
  #tiles = new Map<string, Tile>();
  #bytes = 0;
  #paper: OffscreenCanvas | null = null;
  /** Milliseconds that went into new ones in this frame. */
  #spent = 0;
  /** Something could not be drawn as well as it should be, so another frame is needed. */
  behind = false;

  /** Call before drawing a frame. */
  begin() {
    this.#spent = 0;
    this.behind = false;
  }

  /**
   * Draws a stretch of a recording between two places on the canvas, `density` pixels for each
   * second. `at` is the moment at the left one. `back` is for clips that play backwards. All pixels
   * are real ones, not those of the page.
   */
  draw(context: CanvasRenderingContext2D, media: Id, at: number, back: boolean, density: number, x0: number, x1: number, y: number, height: number, gain: number) {
    const step = Math.ceil(Math.log2(density) * STEPS - 1e-6);
    const seconds = WIDE / 2 ** (step / STEPS);
    // Quiet clips are squeezed. For loud ones there are taller waves, so that they stay sharp.
    const boost = gain > 1 ? 2 ** Math.ceil(Math.log2(gain)) : 1;
    const other = at + (back ? x0 - x1 : x1 - x0) / density;
    const [from, to] = back ? [other, at] : [at, other];
    const place = (moment: number) => Math.round(x0 + Math.abs(moment - at) * density);
    for (let index = Math.floor(from / seconds); index * seconds < to; index++) {
      const [first, last] = [Math.max(from, index * seconds), Math.min(to, (index + 1) * seconds)];
      const [a, b] = [place(first), place(last)];
      this.#put(context, media, step, height, boost, first, last, Math.min(a, b), Math.max(a, b), y, gain, back);
    }
  }

  #put(context: CanvasRenderingContext2D, media: Id, step: number, height: number, boost: number, from: number, to: number, x0: number, x1: number, y: number, gain: number, back: boolean) {
    if (x1 <= x0) return;
    const pieces = this.#cover(media, step, height, boost, from, to);
    if (!pieces) return;
    const size = Math.round((height * gain) / boost);
    context.save();
    context.translate(back ? x0 + x1 : 0, y + Math.round((height - size) / 2));
    if (back) context.scale(-1, 1);
    for (const { tile, start, rate } of pieces) {
      const [first, last] = [Math.max(from, start), Math.min(to, start + WIDE / rate)];
      const across = (x1 - x0) / (to - from);
      const [left, right] = [Math.round(x0 + (first - from) * across), Math.round(x0 + (last - from) * across)];
      if (right > left) context.drawImage(tile.picture, (first - start) * rate, 0, Math.max(0.01, (last - first) * rate), height, left, 0, right - left, size);
    }
    context.restore();
  }

  /** The right tile or, until that is painted, others that show the same. */
  #cover(media: Id, step: number, height: number, boost: number, from: number, to: number): { tile: Tile; start: number; rate: number }[] | null {
    const middle = (from + to) / 2;
    const at = (step: number) => {
      const rate = 2 ** (step / STEPS);
      const index = Math.floor((middle * rate) / WIDE);
      return { rate, index, start: (index * WIDE) / rate, key: `${media}/${height}/${boost}/${step}/${index}` };
    };
    const wanted = at(step);
    let tile = this.#tiles.get(wanted.key) ?? null;
    if (!tile || !this.#isFresh(tile, media, wanted.start + WIDE / wanted.rate)) {
      if (this.#spent < BUDGET) tile = this.#paint(wanted.key, media, wanted.start, wanted.rate, height, boost) ?? tile;
      else this.behind = true;
    }
    if (tile) {
      this.#tiles.delete(wanted.key);
      this.#tiles.set(wanted.key, tile);
      return [{ tile, start: wanted.start, rate: wanted.rate }];
    }
    for (let away = 1; away <= 3 * STEPS; away++) {
      for (const other of [step - away, step + away]) {
        const { rate } = at(other);
        const pieces = [];
        for (let index = Math.floor((from * rate) / WIDE + 1e-6); (index * WIDE) / rate < to - 1e-6; index++) {
          const tile = this.#tiles.get(`${media}/${height}/${boost}/${other}/${index}`);
          if (!tile) break;
          pieces.push({ tile, start: (index * WIDE) / rate, rate });
        }
        const end = pieces.at(-1);
        if (end && end.start + WIDE / rate >= to - 1e-6) return pieces;
      }
    }
    return null;
  }

  #isFresh(tile: Tile, media: Id, end: number) {
    return (tile.final || tile.version === waves.version) && (tile.known >= end || tile.known === waves.known(media));
  }

  #paint(key: string, media: Id, start: number, rate: number, height: number, boost: number): Tile | null {
    const known = waves.known(media);
    const overview = waves.overview(media, rate);
    if (!known || !overview) return null;
    const began = performance.now();
    const { version } = waves;
    const picture = new ImageData(WIDE, height);
    const pixels = new Uint32Array(picture.data.buffer);
    const ink = (INK[2] << 16) | (INK[1] << 8) | INK[0];
    const middle = height / 2;
    let final = true;
    let near: ReturnType<typeof waves.detail> = null;
    for (let x = 0; x < WIDE; x++) {
      const [a, b] = [start + x / rate, start + (x + 1) / rate];
      if (a >= known) break;
      if (!near || a >= near.to) near = waves.detail(media, a, rate);
      if (!near && rate > FINEST) final = false;
      const peaks = near?.peaks ?? overview;
      const offset = near?.from ?? 0;
      const first = Math.min(peaks.low.length - 1, Math.max(0, Math.floor((a - offset) * peaks.rate)));
      const last = Math.min(peaks.low.length, Math.max(first + 1, Math.ceil((b - offset) * peaks.rate)));
      let [low, high, energy] = [0, 0, 0];
      for (let at = first; at < last; at++) {
        low = Math.min(low, peaks.low[at]);
        high = Math.max(high, peaks.high[at]);
        energy += peaks.level[at] ** 2;
      }
      const least = Math.min(0.5, 1.5 / height);
      column(pixels, x, middle - Math.min(1, Math.max(least, high * boost)) * middle, middle + Math.min(1, Math.max(least, -low * boost)) * middle, height, ink, near ? CLOSE : REACH);
      const average = Math.min(1, Math.sqrt(energy / (last - first)) * boost) * middle;
      if (!near && average > 1) column(pixels, x, middle - average, middle + average, height, ink, CORE);
    }
    if (this.#paper?.height !== height) this.#paper = new OffscreenCanvas(WIDE, height);
    this.#paper.getContext("2d")!.putImageData(picture, 0, 0);
    const tile = { picture: this.#paper.transferToImageBitmap(), bytes: WIDE * height * 4, known, final, version };
    this.#keep(key, tile);
    this.#spent += performance.now() - began;
    return tile;
  }

  #keep(key: string, tile: Tile) {
    this.#drop(key);
    this.#tiles.set(key, tile);
    this.#bytes += tile.bytes;
    for (const old of this.#tiles.keys()) {
      if (this.#bytes <= MOST) break;
      this.#drop(old);
    }
  }

  #drop(key: string) {
    const tile = this.#tiles.get(key);
    if (!tile) return;
    this.#tiles.delete(key);
    this.#bytes -= tile.bytes;
    tile.picture.close();
  }

  forget() {
    for (const key of [...this.#tiles.keys()]) this.#drop(key);
    this.#paper = null;
  }
}

/** Fills one column between two heights, with soft ends. */
function column(pixels: Uint32Array, x: number, top: number, bottom: number, height: number, ink: number, opacity: number) {
  const [first, last] = [Math.max(0, Math.floor(top)), Math.min(height - 1, Math.ceil(bottom) - 1)];
  for (let y = first; y <= last; y++) {
    const covered = Math.min(1, y + 1 - top, bottom - y);
    const before = pixels[y * WIDE + x] >>> 24;
    // Never lighter than what is there already.
    pixels[y * WIDE + x] = ((Math.max(before, Math.round(opacity * covered)) << 24) | ink) >>> 0;
  }
}

export const tiles = new Tiles();
