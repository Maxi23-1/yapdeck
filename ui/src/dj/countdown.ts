// The time that is left, told calmly. Estimates jump up and down. This only ever goes down: a bit
// slower when more was left than thought, and a bit faster when it was less.

const SLOWEST = 0.15;
const FASTEST = 3;

export class Countdown {
  #shown: number | null = null;
  #wanted = 0;
  #time = 0;

  start() {
    this.#shown = null;
  }

  report(left: number | null, time: number) {
    if (left === null) return;
    this.at(time);
    this.#wanted = left;
    this.#shown ??= left;
    this.#time = time;
  }

  /** Null until there is a first estimate. */
  at(time: number): number | null {
    if (this.#shown === null) return null;
    const gone = Math.max(0, time - this.#time) / 1000;
    const pace = Math.min(FASTEST, Math.max(SLOWEST, this.#shown / Math.max(0.5, this.#wanted)));
    this.#shown = Math.max(0, this.#shown - gone * pace);
    this.#wanted = Math.max(0, this.#wanted - gone);
    this.#time = time;
    return this.#shown;
  }
}

/** Round numbers, because nobody can know it better: whole minutes, or tens of seconds. */
export function rounded(seconds: number): { unit: "minutes" | "seconds" | "soon"; count: number } {
  if (seconds > 95) return { unit: "minutes", count: Math.ceil(seconds / 60 - 0.25) };
  if (seconds > 8) return { unit: "seconds", count: seconds > 20 ? Math.ceil(seconds / 10) * 10 : Math.ceil(seconds / 5) * 5 };
  return { unit: "soon", count: 0 };
}
