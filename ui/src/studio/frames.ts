// One place for everything that happens once a frame. What moves comes first and what is painted
// last, so that a picture never shows two different moments.

import { flushSync } from "svelte";

type Move = (passed: number) => boolean;

const moves = new Map<Move, number>();
const paints = new Map<object, () => void>();
let asked = false;

function run(now: number) {
  asked = false;
  for (const [move, last] of moves) {
    // After a pause of the whole window things carry on instead of jumping.
    if (move(Math.min(50, Math.max(0, now - last)))) moves.set(move, now);
    else moves.delete(move);
  }
  flushSync();
  const due = [...paints.values()];
  paints.clear();
  due.forEach((paint) => paint());
  if (moves.size || paints.size) ask();
}

function ask() {
  if (!asked) requestAnimationFrame(run);
  asked = true;
}

/** Calls `move` in every frame with the milliseconds since the last one, until it returns false. */
export function animate(move: Move): () => void {
  moves.set(move, performance.now());
  ask();
  return () => moves.delete(move);
}

/** Paints in the next frame, however often it is asked for. What came last for `on` wins. */
export function paintSoon(on: object, paint: () => void) {
  paints.set(on, paint);
  ask();
}

/** Paints now, for when the frame is as good as over. */
export function paintNow(on: object) {
  const paint = paints.get(on);
  paints.delete(on);
  paint?.();
}

export const isStill = () => document.documentElement.dataset.motion === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches;

export const forgetPaint = (on: object) => void paints.delete(on);
