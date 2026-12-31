// The marks of a timeline, and how its moments are written.

const STEPS = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];
/** Pixels between two that have a name. */
const APART = 84;

export interface Mark {
  at: number;
  /** Only every fifth one has one. */
  name: string;
}

const clockOf = (seconds: number, digits: number) => {
  const minutes = Math.floor(seconds / 60);
  const rest = (seconds - minutes * 60).toFixed(digits);
  return `${minutes}:${rest.padStart(digits ? digits + 3 : 2, "0")}`;
};

export function marks(from: number, to: number, width: number): Mark[] {
  if (!(to > from) || !(width > 0)) return [];
  const step = STEPS.find((step) => (step / (to - from)) * width >= APART) ?? STEPS.at(-1)!;
  const digits = step >= 1 ? 0 : step >= 0.1 ? 1 : 2;
  const all: Mark[] = [];
  for (let n = Math.ceil((from / step) * 5); (n * step) / 5 <= to; n++) all.push({ at: (n * step) / 5, name: n % 5 ? "" : clockOf((n / 5) * step, digits) });
  return all;
}

/** Tenths of a second for what is long, hundredths for what is short. */
export const stamp = (seconds: number, total: number, clock: (seconds: number) => string, short: (seconds: number) => string) =>
  total >= 60 ? `${clock(Math.floor(seconds))}.${Math.floor((seconds % 1) * 10)}` : short(seconds);
