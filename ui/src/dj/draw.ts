// Draws the coloured waves. The colours follow the mixer: what is turned down gets smaller, so one
// can see one song melt into the other.

import type { Section, Sheet } from "./api";

export interface Paint {
  low: string;
  mid: string;
  high: string;
  text: string;
  dim: string;
  back: string;
}

function mix(a: string, b: string, t: number): string {
  const part = (hex: string, at: number) => parseInt(hex.slice(at, at + 2), 16);
  const blend = [1, 3, 5].map((at) => Math.round(part(a, at) * (1 - t) + part(b, at) * t));
  return `rgb(${blend.join(" ")})`;
}

export function paints(color: string): Paint {
  const style = getComputedStyle(document.documentElement);
  const read = (name: string) => style.getPropertyValue(name).trim();
  const [text, pane] = [read("--text"), read("--pane").replace(/^#(\w)(\w)(\w)$/, "#$1$1$2$2$3$3")];
  const light = document.documentElement.dataset.theme === "light";
  return {
    low: mix(color, pane, light ? 0.45 : 0.52),
    mid: light ? mix(color, "#000000", 0.12) : color,
    high: light ? mix(color, "#000000", 0.55) : mix(color, "#ffffff", 0.78),
    text,
    dim: read("--faint"),
    back: pane,
  };
}

/** Fits a canvas to its box in real pixels. Returns the size of the box. */
export function fit(canvas: HTMLCanvasElement): { ctx: CanvasRenderingContext2D; width: number; height: number } | null {
  const [width, height, ratio] = [canvas.clientWidth, canvas.clientHeight, devicePixelRatio];
  const ctx = canvas.getContext("2d");
  if (!ctx || !width || !height) return null;
  const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
  if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, width, height);
  return { ctx, width, height };
}

export interface View {
  left: number;
  top: number;
  width: number;
  height: number;
  /** Second of the song at the left edge, and seconds in a pixel. */
  from: number;
  scale: number;
}

/** `gains` are those of low, middle and high frequencies, and `edge` is where the wave stands. */
export function drawWave(ctx: CanvasRenderingContext2D, wave: Uint8Array, columns: number, view: View, paint: Paint, gains: [number, number, number], edge: "middle" | "bottom" = "middle") {
  const perPixel = view.scale * columns;
  // Whole groups of columns, always the same ones, so that nothing flickers while it scrolls.
  const group = Math.max(1, Math.round(perPixel * 2));
  const step = group / perPixel;
  const count = Math.floor(wave.length / 3);
  const first = Math.max(0, Math.floor((view.from * columns) / group));
  const last = Math.min(Math.ceil(count / group), Math.ceil(((view.from + view.width * view.scale) * columns) / group));
  const bar = Math.max(1, step * 0.72);
  const base = edge === "middle" ? view.top + view.height / 2 : view.top + view.height;
  const tall = edge === "middle" ? view.height / 2 : view.height;
  const colors = [paint.low, paint.mid, paint.high];
  const reach = [1, 0.74, 0.5];
  for (let band = 0; band < 3; band++) {
    const gain = Math.min(1.15, Math.sqrt(gains[band])) * reach[band];
    if (gain < 0.01) continue;
    ctx.beginPath();
    for (let at = first; at < last; at++) {
      let top = 0;
      const end = Math.min(count, (at + 1) * group);
      for (let column = at * group; column < end; column++) top = Math.max(top, wave[column * 3 + band]);
      const height = Math.max(0.5, (top / 255) * tall * gain);
      const x = view.left + (at * group) / perPixel - view.from / view.scale;
      if (edge === "middle") ctx.rect(x, base - height, bar, height * 2);
      else ctx.rect(x, base - height, bar, height);
    }
    ctx.fillStyle = colors[band];
    ctx.fill();
  }
}

export function drawBeats(ctx: CanvasRenderingContext2D, sheet: Sheet, view: View, paint: Paint) {
  const { beats, downbeat } = sheet;
  const to = view.from + view.width * view.scale;
  const pixels = beats.length > 1 ? (beats[1] - beats[0]) / view.scale : 0;
  let index = lowerBound(beats, view.from);
  ctx.fillStyle = paint.text;
  for (; index < beats.length && beats[index] < to; index++) {
    const place = (((index - downbeat) % 4) + 4) % 4;
    if (place && pixels < 14) continue;
    const x = Math.round(view.left + (beats[index] - view.from) / view.scale);
    ctx.globalAlpha = place ? 0.16 : 0.5;
    const tall = place ? 5 : 9;
    ctx.fillRect(x, view.top, 1, tall);
    ctx.fillRect(x, view.top + view.height - tall, 1, tall);
  }
  ctx.globalAlpha = 1;
}

export function drawSections(ctx: CanvasRenderingContext2D, sections: Section[], view: View, color: string, names: Record<Section["label"], string>, slim = false) {
  const tall = slim ? 14 : 17;
  ctx.font = slim ? "640 10.5px 'Onest Variable', sans-serif" : "620 11.5px 'Onest Variable', sans-serif";
  ctx.textBaseline = "top";
  sections.forEach((section, at) => {
    const x = view.left + (section.from - view.from) / view.scale;
    const end = view.left + (section.to - view.from) / view.scale;
    if (end < view.left || x > view.left + view.width) return;
    ctx.fillStyle = color;
    ctx.fillRect(Math.round(x), view.top, 2, view.height);
    // The name stays in sight for as long as the part does.
    if (at && sections[at - 1].label === section.label) return;
    const name = names[section.label];
    const wide = ctx.measureText(name).width + 12;
    const left = Math.min(Math.max(x, view.left), end - wide);
    ctx.beginPath();
    ctx.roundRect(left, view.top, wide, tall, [0, 0, 7, 0]);
    ctx.fill();
    ctx.fillStyle = "#17130f";
    ctx.fillText(name, left + 6, view.top + (slim ? 2 : 3.5));
  });
}

export function lowerBound(sorted: number[], value: number): number {
  let [low, high] = [0, sorted.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (sorted[middle] < value) low = middle + 1;
    else high = middle;
  }
  return low;
}
