/** Pad colours. All carry the same dark ink, so any of them can sit next to any other. */
export const PALETTE = [
  "#ff7d68",
  "#ffa351",
  "#ffcb4a",
  "#cbe063",
  "#82da88",
  "#5fd9bd",
  "#70cbf4",
  "#8fb1ff",
  "#b8a0ff",
  "#f59fe2",
  "#ff93ad",
  "#dccfb8",
] as const;

export function paint(index: number): string {
  return PALETTE[((index % PALETTE.length) + PALETTE.length) % PALETTE.length];
}

/** A stable colour for something that has not been given one. */
export function hashColor(text: string): number {
  let hash = 7;
  for (const char of text) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
  return hash % PALETTE.length;
}

function channels(hex: string): number[] {
  return [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
}

/** Moves a hex colour towards black (negative) or white (positive), -1 to 1. */
export function shade(hex: string, amount: number): string {
  const to = amount < 0 ? 0 : 255;
  const part = Math.abs(amount);
  return (
    "#" +
    channels(hex)
      .map((value) => Math.round(value + (to - value) * part))
      .map((value) => value.toString(16).padStart(2, "0"))
      .join("")
  );
}
