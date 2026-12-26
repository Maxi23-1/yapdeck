// Key images. The Stream Deck app draws only basic SVG: no clipping, masks, filters or CSS.
import { creature, shade } from "./creature";
import type { Look } from "./protocol";

export const SIZE = 144;
const PALETTE = [
  "#ff7d68", "#ffa351", "#ffcb4a", "#cbe063", "#82da88", "#5fd9bd",
  "#70cbf4", "#8fb1ff", "#b8a0ff", "#f59fe2", "#ff93ad", "#dccfb8",
];
const INK = "#17130f";
const NIGHT = "#212327";
const PAPER = "#f5f4f1";
const DIM = "#a2a3a9";
const FONT = process.platform === "darwin" ? "Helvetica Neue" : "Segoe UI";
const EMOJI_FONT = process.platform === "darwin" ? "Apple Color Emoji" : "Segoe UI Emoji";

export function paint(index: number): string {
  return PALETTE[((index % 12) + 12) % 12];
}

/** The colour the app gives a sound that has none of its own. */
export function hashColor(text: string): number {
  let hash = 7;
  for (const char of text) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
  return hash % 12;
}

/** Voices can come from files made by strangers, and their colour becomes markup. */
export function safeColor(color: string | undefined): string {
  return color && /^#[0-9a-f]{6}$/i.test(color) ? color : PALETTE[9];
}

const escape = (text: string) =>
  text
    // Control characters are not allowed in SVG at all.
    .replace(/[\u0000-\u001f\ufffe\uffff]/g, " ")
    .replace(/[&<>"']/g, (char) => `&#${char.charCodeAt(0)};`);

/** About how wide a character is, in parts of the font size. SVG here cannot measure or wrap. */
function widthOf(text: string): number {
  let width = 0;
  for (const char of text) {
    if (/[ilj.,:;'!|()\[\]ftrI ]/.test(char)) width += 0.34;
    else if (/[mwMW@%]/.test(char)) width += 0.9;
    else if (/[A-Z0-9]/.test(char)) width += 0.65;
    else width += char.codePointAt(0)! > 0x2e7f ? 1 : 0.56;
  }
  return width;
}

function shorten(text: string, room: number): string {
  if (widthOf(text) <= room) return text;
  const chars = [...text];
  while (chars.length && widthOf(chars.join("")) + 0.8 > room) chars.pop();
  return `${chars.join("").trimEnd()}…`;
}

function wrap(text: string, room: number, most: number): string[] {
  const lines: string[] = [];
  let rest = text.trim().replace(/\s+/g, " ");
  while (rest && lines.length < most - 1) {
    if (widthOf(rest) <= room) break;
    const words = rest.split(" ");
    let count = 1;
    while (count < words.length && widthOf(words.slice(0, count + 1).join(" ")) <= room) count++;
    lines.push(shorten(words.slice(0, count).join(" "), room));
    rest = words.slice(count).join(" ");
  }
  if (rest) lines.push(shorten(rest, room));
  return lines;
}

function write(text: string, x: number, y: number, size: number, fill: string, more = ""): string {
  return `<text x="${x}" y="${y}" font-family="${FONT}" font-size="${size}" font-weight="700" fill="${fill}" ${more}>${escape(text)}</text>`;
}

function heading(text: string, fill: string, most = 2, size = 23): string {
  return wrap(text, (SIZE - 22) / size, most)
    .map((words, row) => write(words, 12, 32 + row * (size + 3), size, fill))
    .join("");
}

const cover = (fill: string) => `<rect width="${SIZE}" height="${SIZE}" fill="${fill}"/>`;

function finish(content: string, isFaded = false): string {
  const veil = isFaded ? `<rect width="${SIZE}" height="${SIZE}" fill="#000" opacity=".62"/>` : "";
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}">${content}${veil}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

function clock(seconds: number): string {
  const whole = Math.max(0, Math.ceil(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** Strokes on a grid of 20, like the icons in the app. */
function icon(d: string, x: number, y: number, size: number, color: string, isSolid = false): string {
  const paint = isSolid
    ? `fill="${color}"`
    : `fill="none" stroke="${color}" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"`;
  return `<g transform="translate(${x} ${y}) scale(${size / 20})"><path d="${d}" ${paint}/></g>`;
}

const ICONS = {
  shuffle:
    "M3.5 6h2.3c3.6 0 4.8 8 8.4 8h2.3M3.5 14h2.3c1.2 0 2.1-.9 2.9-2M11.3 8c.8-1.1 1.7-2 2.9-2h2.3M14.6 4l2 2-2 2M14.6 12l2 2-2 2",
  ear: "M6.2 7.8a3.9 3.9 0 1 1 7.8 0c0 3-3 3.3-3 5.8a2.1 2.1 0 0 1-4 .9M8.6 8a1.5 1.5 0 0 1 3 0",
  headphones:
    "M4 13v-2.6a6 6 0 0 1 12 0V13M4 11.8h1.6a1 1 0 0 1 1 1v2.4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1zM16 11.8h-1.6a1 1 0 0 0-1 1v2.4a1 1 0 0 0 1 1h.6a1 1 0 0 0 1-1z",
  people:
    "M7.6 9.4a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4ZM2.7 16c0-2.7 2.2-4.4 4.9-4.4s4.9 1.7 4.9 4.4M13 4.4a2.7 2.7 0 0 1 0 4.7M14.6 12c1.6.6 2.7 2 2.7 4",
  stop: "M6.5 5h7A1.5 1.5 0 0 1 15 6.5v7a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 5 13.5v-7A1.5 1.5 0 0 1 6.5 5Z",
} as const;

export type SoundKey = {
  title: string;
  emoji: string | null;
  color: number;
  /** Null while silent. */
  playing: { part: number; left: number } | null;
  isFaded: boolean;
};

export function soundKey({ title, emoji, color, playing, isFaded }: SoundKey): string {
  const tone = paint(color);
  const flood = playing
    ? cover(shade(tone, -0.34)) +
      `<rect width="${Math.round(playing.part * SIZE)}" height="${SIZE}" fill="${shade(tone, 0.24)}"/>`
    : cover(tone);
  const picture = emoji
    ? `<text x="${SIZE - 38}" y="${SIZE - 16}" font-family="${EMOJI_FONT}" font-size="54" text-anchor="middle">${escape(emoji)}</text>`
    : "";
  const time = playing ? write(clock(playing.left), 12, SIZE - 14, 21, INK) : "";
  return finish(flood + heading(title, INK, emoji ? 2 : 4) + picture + time, isFaded);
}

export function randomKey(name: string, color: number | null, isFaded: boolean): string {
  const tone = color === null ? NIGHT : paint(color);
  const ink = color === null ? PAPER : INK;
  return finish(cover(tone) + heading(name, ink) + icon(ICONS.shuffle, 78, 80, 54, ink), isFaded);
}

/** A key that still has to be set up, or whose sound is gone. */
export function blankKey(text: string): string {
  return finish(cover(NIGHT) + heading(text, DIM, 4));
}

function standing(look: Look, color: string, x: number, y: number, scale: number): string {
  return `<g transform="translate(${x} ${y}) scale(${scale})">${creature(look, color)}</g>`;
}

export function voiceKey(name: string, look: Look, color: string, isOn: boolean, isFaded: boolean): string {
  const tone = safeColor(color);
  const ring = isOn ? `<rect x="4" y="4" width="136" height="136" rx="14" fill="none" stroke="#fff" stroke-width="8"/>` : "";
  const lines = wrap(name, (SIZE - 30) / 20, 2);
  const title = lines.map((words, row) => write(words, 15, 33 + row * 22, 20, INK)).join("");
  // A creature with a hat needs the room a second line takes.
  const y = (lines.length > 1 ? 64 : 52) - (isOn ? 6 : 0);
  return finish(cover(tone) + standing(look, tone, 50, y, 0.88) + title + ring, isFaded);
}

export function effectsKey(look: Look, color: string, isOn: boolean, isFaded: boolean): string {
  const tone = isOn ? safeColor(color) : "#85868c";
  return finish(
    cover(isOn ? tone : NIGHT) +
      standing(look, tone, 34, 46, 1.04) +
      write(isOn ? "On" : "Off", 12, 33, 24, isOn ? INK : DIM),
    isFaded,
  );
}

export function hearKey(isOn: boolean, accent: number, isFaded: boolean): string {
  const ink = isOn ? INK : DIM;
  return finish(
    cover(isOn ? paint(accent) : NIGHT) + write(isOn ? "On" : "Off", 12, 33, 24, ink) + icon(ICONS.ear, 34, 36, 88, ink),
    isFaded,
  );
}

export function stopKey(left: number | null, isFaded: boolean): string {
  const ink = left === null ? DIM : INK;
  const words = left === null ? "Stop" : clock(left);
  return finish(
    cover(left === null ? NIGHT : PAPER) +
      icon(ICONS.stop, 24, 12, 96, ink, true) +
      write(words, SIZE / 2, 128, 25, ink, 'text-anchor="middle"'),
    isFaded,
  );
}

export type VolumeTarget = "monitor" | "mic";

export function volumeKey(target: VolumeTarget, change: number, volume: number, most: number, isFaded: boolean): string {
  const filled = Math.round((volume / most) * 120);
  const picture = target === "mic" ? ICONS.people : ICONS.headphones;
  return finish(
    cover(NIGHT) +
      icon(picture, 10, 10, 46, DIM) +
      write(change < 0 ? "−" : "+", 116, 46, 48, PAPER, 'text-anchor="middle"') +
      write(`${Math.round(volume * 100)}%`, 12, 104, 33, PAPER) +
      `<rect x="12" y="118" width="120" height="10" rx="5" fill="#3a3c42"/>` +
      (filled > 0 ? `<rect x="12" y="118" width="${filled}" height="10" rx="5" fill="${PALETTE[9]}"/>` : ""),
    isFaded,
  );
}

/** The picture beside the bar on the touch strip. */
export function volumeIcon(target: VolumeTarget, isFaded: boolean): string {
  return finish(icon(target === "mic" ? ICONS.people : ICONS.headphones, 12, 12, 120, isFaded ? "#55575d" : PAPER));
}
