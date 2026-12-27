// Paints the timeline. Waveforms are too many shapes for the page itself, so they go on a canvas.

import type { Clip } from "../lib/api";
import { envelope, lineAt, sourceAt } from "./edit";
import { waves } from "./waves.svelte";

export const RULER = 26;
export const GAP = 6;
/** The name on top of a clip, which is also where it is taken to move it. */
export const STRIP = 20;
/** The volume line shows levels up to this. */
export const TOP_LEVEL = 2;

export interface Theme {
  text: string;
  dim: string;
  faint: string;
  lane: string;
  hover: string;
  pane: string;
}

export function readTheme(): Theme {
  const style = getComputedStyle(document.documentElement);
  const read = (name: string) => style.getPropertyValue(name).trim();
  return { text: read("--text"), dim: read("--dim"), faint: read("--faint"), lane: read("--pane"), hover: read("--hover"), pane: read("--bg") };
}

const INK = "#17130f";
const FONT = '"Onest Variable", "Segoe UI", system-ui, sans-serif';

/** Sizes the canvas for sharp lines and returns a context that counts in CSS pixels. */
export function prepare(canvas: HTMLCanvasElement, width: number, height: number): CanvasRenderingContext2D {
  const ratio = devicePixelRatio || 1;
  const [w, h] = [Math.max(1, Math.round(width * ratio)), Math.max(1, Math.round(height * ratio))];
  if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
  const context = canvas.getContext("2d")!;
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  context.clearRect(0, 0, width, height);
  return context;
}

const STEPS = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1200, 3600];

export function label(seconds: number, step: number): string {
  const digits = step >= 1 ? 0 : step >= 0.1 ? 1 : step >= 0.01 ? 2 : 3;
  const units = Math.round(seconds * 10 ** digits);
  const second = 10 ** digits;
  const minutes = Math.floor(units / (60 * second));
  const rest = ((units - minutes * 60 * second) / second).toFixed(digits).padStart(digits ? 3 + digits : 2, "0");
  return `${minutes}:${rest}`;
}

export function drawRuler(context: CanvasRenderingContext2D, theme: Theme, from: number, scale: number, width: number) {
  const step = STEPS.find((step) => step * scale >= 74) ?? 7200;
  const minor = step / 5;
  context.font = `560 11px ${FONT}`;
  context.textBaseline = "middle";
  context.textAlign = "left";
  for (let at = Math.floor(from / minor); at * minor * scale <= (from * scale + width); at++) {
    const x = Math.round((at * minor - from) * scale) + 0.5;
    const major = at % 5 === 0;
    context.fillStyle = theme.faint;
    context.globalAlpha = major ? 0.9 : 0.4;
    context.fillRect(x - 0.5, major ? RULER - 9 : RULER - 5, 1, major ? 6 : 2);
    if (major) {
      context.globalAlpha = 1;
      context.fillStyle = theme.dim;
      context.fillText(label(at * minor, step), x + 4, 9);
    }
  }
  context.globalAlpha = 1;
}

export interface Look {
  color: string;
  selected: boolean;
  /** Under the pointer, so its handles show. */
  hovered: boolean;
  /** Nobody hears it. */
  silent: boolean;
  /** Being moved. */
  lifted: boolean;
  lines: boolean;
}

export const levelToY = (level: number, y: number, height: number) => y + STRIP + 5 + (1 - Math.min(TOP_LEVEL, level) / TOP_LEVEL) * (height - STRIP - 10);

export function drawClip(
  context: CanvasRenderingContext2D, theme: Theme, clip: Clip, name: string, look: Look,
  view: { from: number; scale: number; width: number }, y: number, height: number,
) {
  const { from, scale, width } = view;
  const left = (clip.start - from) * scale;
  const right = left + clip.length * scale;
  if (right < -4 || left > width + 4) return;
  // Far past the edges nothing is seen, and long shapes lose precision.
  const [x0, x1] = [Math.max(left, -30), Math.min(right, width + 30)];
  const w = Math.max(2, x1 - x0 - 1);

  context.save();
  if (look.lifted) {
    context.shadowColor = "rgb(0 0 0 / 0.45)";
    context.shadowBlur = 18;
    context.shadowOffsetY = 6;
  }
  context.globalAlpha = look.silent ? 0.38 : 1;
  context.fillStyle = look.color;
  context.beginPath();
  context.roundRect(x0, y, w, height, Math.min(9, w / 2));
  context.fill();
  context.shadowColor = "transparent";
  context.clip();

  context.fillStyle = look.selected ? "rgb(255 255 255 / 0.42)" : "rgb(0 0 0 / 0.1)";
  context.fillRect(x0, y, w, STRIP);

  drawWave(context, clip, left, Math.max(0, Math.floor(x0)), Math.min(width, Math.ceil(x1)), scale, y + STRIP, height - STRIP);

  // What the name says, at the part of the clip that is on screen.
  const at = Math.max(left, 0) + 9;
  const marks = [clip.speed !== 1 ? `×${+clip.speed.toFixed(2)}` : "", clip.reverse ? "◂◂" : "", clip.effects.some((effect) => effect.enabled) || clip.pitch ? "FX" : ""].filter(Boolean).join("  ");
  const room = x1 - at - 8;
  context.textBaseline = "middle";
  context.textAlign = "left";
  context.fillStyle = INK;
  if (room > 26) {
    context.font = `750 10px ${FONT}`;
    const extra = marks ? context.measureText(marks).width + 10 : 0;
    if (marks && room > extra + 30) context.fillText(marks, Math.min(x1, width) - extra, y + STRIP / 2 + 0.5);
    context.font = `650 11.5px ${FONT}`;
    context.fillText(shorten(context, name, Math.min(x1, width) - at - extra - 6), at, y + STRIP / 2 + 0.5);
  }

  if (clip.fadeIn > 0 || clip.fadeOut > 0) {
    context.strokeStyle = INK;
    context.globalAlpha *= 0.55;
    context.lineWidth = 1.5;
    context.beginPath();
    for (const [start, end] of [[0, clip.fadeIn], [clip.length - clip.fadeOut, clip.length]]) {
      const [a, b] = [Math.max(x0, left + start * scale), Math.min(x1, left + end * scale)];
      for (let x = a; x <= b; x += 2) {
        const seconds = (x - left) / scale;
        const flat = { ...clip, points: [] };
        const top = y + STRIP + 3 + (1 - envelope(flat, seconds)) * (height - STRIP - 6);
        x === a ? context.moveTo(x, top) : context.lineTo(x, top);
      }
    }
    context.stroke();
    context.globalAlpha = look.silent ? 0.38 : 1;
  }

  if (look.lines) drawLine(context, clip, left, x0, x1, scale, y, height);
  context.restore();

  if (look.selected) {
    context.strokeStyle = theme.text;
    context.lineWidth = 2;
    context.beginPath();
    context.roundRect(x0 + 1, y + 1, w - 2, height - 2, Math.min(8, w / 2));
    context.stroke();
  }
  if ((look.hovered || look.selected) && !look.lines && right - left > 44) {
    for (const x of [left + clip.fadeIn * scale, right - clip.fadeOut * scale]) {
      context.beginPath();
      context.arc(Math.min(Math.max(x, left + 9), right - 10), y + STRIP + 8, 4.5, 0, 7);
      context.fillStyle = "#fff";
      context.fill();
      context.strokeStyle = INK;
      context.lineWidth = 1.6;
      context.stroke();
    }
  }
}

function shorten(context: CanvasRenderingContext2D, text: string, room: number): string {
  if (context.measureText(text).width <= room) return text;
  let [low, high] = [0, text.length];
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (context.measureText(`${text.slice(0, middle).trimEnd()}…`).width <= room) low = middle;
    else high = middle - 1;
  }
  return low ? `${text.slice(0, low).trimEnd()}…` : "";
}

/** Two shapes: how far the wave reaches, and in it the average, which shows where it is loud. */
function drawWave(context: CanvasRenderingContext2D, clip: Clip, left: number, x0: number, x1: number, scale: number, y: number, height: number) {
  const middle = y + height / 2;
  const reach = height / 2 - 4;
  const perStep = scale / clip.speed;
  const overview = waves.overview(clip.media, perStep);
  if (!overview || x1 <= x0) {
    context.fillStyle = "rgb(23 19 15 / 0.25)";
    context.fillRect(x0, middle - 1, x1 - x0, 2);
    return;
  }
  const outer = new Path2D();
  const inner = new Path2D();
  let tile: ReturnType<typeof waves.detail> = null;
  let missed = -1;
  const varied = clip.points.length || clip.fadeIn || clip.fadeOut;
  for (let x = x0; x < x1; x++) {
    const seconds = (x - left) / scale;
    if (seconds < 0 || seconds >= clip.length) continue;
    const gain = clip.gain * (varied ? envelope(clip, seconds) : 1);
    const [one, two] = [sourceAt(clip, seconds), sourceAt(clip, Math.min(clip.length, seconds + 1 / scale))];
    const [a, b] = one < two ? [one, two] : [two, one];
    if (tile && (a < tile.from || a >= tile.to)) tile = null;
    if (!tile && missed !== Math.floor(a * 20)) {
      tile = waves.detail(clip.media, a, perStep);
      if (!tile) missed = Math.floor(a * 20);
    }
    const peaks = tile?.peaks ?? overview;
    const offset = tile?.from ?? 0;
    const first = Math.min(peaks.low.length - 1, Math.max(0, Math.floor((a - offset) * peaks.rate)));
    const last = Math.min(peaks.low.length, Math.max(first + 1, Math.ceil((b - offset) * peaks.rate)));
    let [low, high, energy] = [1, -1, 0];
    for (let at = first; at < last; at++) {
      low = Math.min(low, peaks.low[at]);
      high = Math.max(high, peaks.high[at]);
      energy += peaks.level[at] ** 2;
    }
    const top = middle - Math.min(1, Math.max(0.012, high * gain)) * reach;
    const bottom = middle + Math.min(1, Math.max(0.012, -low * gain)) * reach;
    outer.rect(x, top, 1, bottom - top);
    if (!tile) {
      const average = Math.min(1, Math.sqrt(energy / (last - first)) * gain) * reach;
      if (average > 0.6) inner.rect(x, middle - average, 1, average * 2);
    }
  }
  context.fillStyle = tile ? "rgb(23 19 15 / 0.82)" : "rgb(23 19 15 / 0.5)";
  context.fill(outer);
  context.fillStyle = "rgb(23 19 15 / 0.62)";
  context.fill(inner);
}

function drawLine(context: CanvasRenderingContext2D, clip: Clip, left: number, x0: number, x1: number, scale: number, y: number, height: number) {
  const at = (seconds: number) => levelToY(lineAt(clip.points, seconds), y, height);
  context.beginPath();
  context.moveTo(x0, at((x0 - left) / scale));
  for (const [seconds, level] of clip.points) {
    const x = left + seconds * scale;
    if (x > x0 && x < x1) context.lineTo(x, levelToY(level, y, height));
  }
  context.lineTo(x1, at((x1 - left) / scale));
  context.lineWidth = 4.5;
  context.strokeStyle = "rgb(23 19 15 / 0.55)";
  context.stroke();
  context.lineWidth = 2;
  context.strokeStyle = "#fff";
  context.stroke();
  for (const [seconds, level] of clip.points) {
    context.beginPath();
    context.arc(left + seconds * scale, levelToY(level, y, height), 5, 0, 7);
    context.fillStyle = "#fff";
    context.fill();
    context.lineWidth = 1.6;
    context.strokeStyle = INK;
    context.stroke();
  }
}

/** The whole project in one narrow strip. */
export function drawOverview(context: CanvasRenderingContext2D, tracks: { color: string; clips: Clip[] }[], length: number, width: number, height: number) {
  const scale = width / length;
  const row = height / Math.max(1, tracks.length);
  tracks.forEach(({ color, clips }, index) => {
    const middle = (index + 0.5) * row;
    context.fillStyle = color;
    for (const clip of clips) {
      const [x0, x1] = [clip.start * scale, (clip.start + clip.length) * scale];
      const peaks = waves.overview(clip.media, scale / clip.speed);
      for (let x = x0; x < Math.max(x1 - 1, x0 + 1); x += 2) {
        const at = peaks ? Math.floor(sourceAt(clip, (x - x0) / scale) * peaks.rate) : 0;
        const level = peaks ? Math.max(peaks.high[at] ?? 0, -(peaks.low[at] ?? 0)) * Math.min(1.5, clip.gain) : 0.1;
        const size = Math.max(1, Math.min(1, level) * (row - 2));
        context.fillRect(x, middle - size / 2, 1.4, size);
      }
    }
  });
}
