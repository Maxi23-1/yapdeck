// A hand on the record, whether it turns the disc or pushes the wave. What it does is drawn at once,
// and told to the decks once for every frame.

export interface Record {
  hold(): void;
  drag(seconds: number): void;
  /** `speed` is that of the hand, in seconds of the song for each second. */
  letGo(speed: number): void;
}

/** Only the last moment before letting go decides how fast it was thrown, in milliseconds. */
const MOMENT = 70;

export class Hand {
  #record: Record;
  #moves: { time: number; by: number }[] = [];

  constructor(record: Record) {
    this.#record = record;
    record.hold();
  }

  move(by: number, time: number) {
    if (!by) return;
    this.#record.drag(by);
    this.#moves.push({ time, by });
    while (this.#moves[0].time < time - MOMENT) this.#moves.shift();
  }

  speed(time: number): number {
    const recent = this.#moves.filter((move) => move.time > time - MOMENT);
    return recent.reduce((sum, move) => sum + move.by, 0) / (MOMENT / 1000);
  }

  release(time: number) {
    this.#record.letGo(this.speed(time));
  }
}

type Point = [number, number];

/**
 * Degrees that a disc turns when it is moved from one point to another, both seen from its middle.
 * Right in the middle a small move would be half a turn, so the hand counts as a bit further out there.
 */
export function turned(from: Point, to: Point, radius: number): number {
  const near = radius * 0.3;
  const [a, b] = [Math.hypot(...from), Math.hypot(...to)];
  const cross = from[0] * to[1] - from[1] * to[0];
  if (a >= near && b >= near) return (Math.atan2(cross, from[0] * to[0] + from[1] * to[1]) * 180) / Math.PI;
  return ((cross / Math.max(near, a) / near) * 180) / Math.PI;
}

/** Every point the pointer went through, not only where it was at the last frame. */
export const steps = (event: PointerEvent): PointerEvent[] => {
  const all = event.getCoalescedEvents?.() ?? [];
  return all.length ? all : [event];
};
