import type { Look } from "./protocol";

const INK = "#1d1512";

/** Moves a hex colour towards black (negative) or white (positive), -1 to 1. */
export function shade(hex: string, amount: number): string {
  const to = amount < 0 ? 0 : 255;
  const channels = [1, 3, 5].map((at) => {
    const value = parseInt(hex.slice(at, at + 2), 16);
    return Math.round(value + (to - value) * Math.abs(amount));
  });
  return `#${channels.map((value) => value.toString(16).padStart(2, "0")).join("")}`;
}

const BODIES: Record<string, string> = {
  blob: "M50 14c22 0 34 15 35 34 1 22-9 40-35 40S14 72 15 49c1-20 13-35 35-35Z",
  round: "M50 14a37 37 0 1 1 0 74 37 37 0 0 1 0-74Z",
  square: "M28 16h44a14 14 0 0 1 14 14v44a14 14 0 0 1-14 14H28a14 14 0 0 1-14-14V30a14 14 0 0 1 14-14Z",
  tall: "M50 6c17 0 26 11 26 28v38c0 11-8 17-26 17s-26-6-26-17V34C24 17 33 6 50 6Z",
  wide: "M34 27h32c17 0 28 13 28 30S83 87 66 87H34C17 87 6 74 6 57s11-30 28-30Z",
  spiky:
    "m50 7 9 13 15-7 1 16 16 1-6 15 13 9-13 9 6 15-16 2-3 15-15-7-7 5-7-5-15 7-3-15-16-2 6-15L2 54l13-9-6-15 16-1 1-16 15 7Z",
  ghost:
    "M50 10c22 0 33 16 33 37v43c0 2-3 3-5 1l-7-6-8 7c-1 1-3 1-4 0l-9-7-9 7c-1 1-3 1-4 0l-8-7-7 6c-2 2-5 1-5-1V47c0-21 11-37 33-37Z",
  bot: "M24 22h52a8 8 0 0 1 8 8v8h4a4 4 0 0 1 4 4v14a4 4 0 0 1-4 4h-4v18a8 8 0 0 1-8 8H24a8 8 0 0 1-8-8V60h-4a4 4 0 0 1-4-4V42a4 4 0 0 1 4-4h4v-8a8 8 0 0 1 8-8Z",
  drop: "M50 5c5 14 33 29 33 52 0 20-14 31-33 31S17 77 17 57C17 34 45 19 50 5Z",
  cloud: "M30 33c3-13 17-19 29-13 8 3 12 9 13 16 12 1 21 10 21 23 0 15-10 25-24 25H30C16 84 6 75 6 60c0-14 10-25 24-27Z",
  bean: "M40 11c18-5 35 6 38 23 2 13-4 17-3 27 1 14-8 26-25 27-19 1-31-11-32-29-1-22 4-43 22-48Z",
  hex: "M44 11a12 12 0 0 1 12 0l24 14a12 12 0 0 1 6 10v31a12 12 0 0 1-6 10L56 90a12 12 0 0 1-12 0L20 76a12 12 0 0 1-6-10V35a12 12 0 0 1 6-10Z",
};

const path = (d: string, fill: string, more = "") => `<path d="${d}" fill="${fill}" ${more}/>`;
const line = (d: string, width: number, color = INK) =>
  path(d, "none", `stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"`);
const edge = (width: number) => `stroke="${INK}" stroke-width="${width}" stroke-linejoin="round"`;
const circle = (x: number, y: number, r: number, fill: string, more = "") =>
  `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}" ${more}/>`;
const oval = (x: number, y: number, rx: number, ry: number, fill: string, more = "") =>
  `<ellipse cx="${x}" cy="${y}" rx="${rx}" ry="${ry}" fill="${fill}" ${more}/>`;
const box = (x: number, y: number, width: number, height: number, r: number, fill: string) =>
  `<rect x="${x}" y="${y}" width="${width}" height="${height}" rx="${r}" fill="${fill}"/>`;

function eye(x: number, r: number, pupil: number): string {
  return circle(x, 43, r, "#fff") + circle(x + 1, 44, pupil, INK) + circle(x + 2.4, 42, pupil * 0.32, "#fff");
}

function star(x: number): string {
  const points = Array.from({ length: 10 }, (_, n) => {
    const r = n % 2 ? 3.6 : 8.6;
    const angle = (n * Math.PI) / 5 - Math.PI / 2;
    return `${(x + r * Math.cos(angle)).toFixed(1)} ${(43 + r * Math.sin(angle)).toFixed(1)}`;
  });
  return `M${points.join("L")}Z`;
}

function drawEyes(kind: string, color: string): string {
  const dark = shade(color, -0.2);
  const sleepy =
    eye(36, 8.5, 4.2) + eye(64, 8.5, 4.2) + path("M26 43a10 10 0 0 1 20 0ZM54 43a10 10 0 0 1 20 0Z", shade(color, 0.08));
  switch (kind) {
    case "big":
      return eye(35, 11.5, 6) + eye(64, 11.5, 6);
    case "sleepy":
      return sleepy;
    case "tired":
      return sleepy + line("M30 55q6 3 12 0M58 55q6 3 12 0", 2.4, dark);
    case "angry":
      return eye(36, 8, 4.2) + eye(64, 8, 4.2) + line("M25 31 46 40M75 31 54 40", 5);
    case "cyclops":
      return eye(50, 15, 8);
    case "three":
      return eye(28, 7, 3.8) + eye(50, 8.5, 4.6) + eye(72, 7, 3.8);
    case "visor":
      return box(21, 34, 58, 17, 8.5, INK) + box(27, 39, 22, 6, 3, color);
    case "wink":
      return eye(36, 9, 5) + line("M56 44q8-8 16 0", 4);
    case "spiral":
      return [35, 65]
        .map((x) => circle(x, 43, 10.5, "#fff") + line(`M${x} 43a2 2 0 0 1 4 0a4 4 0 0 1-8 0a6 6 0 0 1 12 0a8 8 0 0 1-8 7`, 2.2))
        .join("");
    case "star":
      return path(star(36) + star(65), "#fff", edge(2.4));
    case "cross":
      return line("m30 37 12 12M42 37 30 49M58 37l12 12M70 37 58 49", 4.2);
    default:
      return (
        oval(37, 43, 4.6, 6, INK) + oval(63, 43, 4.6, 6, INK) + circle(38.5, 40.5, 1.5, "#fff") + circle(64.5, 40.5, 1.5, "#fff")
      );
  }
}

function drawMouth(kind: string, skin: string): string {
  const smile = path("M33 61q17 9 34 0q-1 15-17 15T33 61Z", INK);
  switch (kind) {
    case "flat":
      return box(38, 65, 24, 4, 2, INK);
    case "zigzag":
      return line("M31 64l6 5 6-5 7 5 7-5 6 5 6-5", 4);
    case "grill":
      return box(31, 60, 38, 13, 4, INK) + path("M40.5 60v13M50 60v13M59.5 60v13", "none", `stroke="${skin}" stroke-width="2.6"`);
    case "beak":
      return path("M50 53 34 64h32Z", "#ffb43d", edge(2.4)) + path("M37 66h26L50 75Z", "#f0992a", edge(2.4));
    case "small":
      return oval(50, 65, 4, 3.4, INK);
    case "open":
      return path("M35 60h30c0 13-6 19-15 19S35 73 35 60Z", INK) + oval(50, 74, 8, 4.5, "#ff7f8c");
    case "fangs":
      return smile + path("M38 63.5l3.5 8 3.5-6.5ZM62 63.5l-3.5 8-3.5-6.5Z", "#fff");
    case "teeth":
      return smile + path("M36 63q14 6 28 0l-2 6q-12 4-24 0Z", "#fff");
    case "tongue":
      return smile + path("M43 70h15v6a7.5 7.5 0 0 1-15 0Z", "#ff7f8c");
    default:
      return smile;
  }
}

/** What sits behind the head, and what sits on it. */
function drawTop(kind: string, color: string): [string, string] {
  switch (kind) {
    case "horns":
      return [path("M27 27C17 22 13 12 16 3c5 8 12 11 21 13ZM73 27c10-5 14-15 11-24-5 8-12 11-21 13Z", "#fff4e2"), ""];
    case "ears":
      return [
        path("M22 34 18 5c10 2 19 9 23 17ZM78 34 82 5c-10 2-19 9-23 17Z", shade(color, 0.5)) +
          path("m26 25-3-12c5 2 9 5 11 9ZM74 25l3-12c-5 2-9 5-11 9Z", shade(color, -0.2)),
        "",
      ];
    case "antenna":
      return [line("M50 18V4", 3) + circle(50, 4, 5, "#fff", edge(2.4)), ""];
    case "bolt":
      return [path("M54-2 41 13h8l-4 11 15-15h-9Z", "#fff", edge(2)), ""];
    case "mohawk":
      return [path("M36 22c-3-9 1-12 1-19 5 2 6 6 7 9 0-6 3-9 6-13 3 4 6 7 6 13 1-3 2-7 7-9 0 7 4 10 1 19Z", INK), ""];
    case "halo":
      return ["", oval(50, 7, 21, 5.5, "none", 'stroke="#fff3b0" stroke-width="4.5"')];
    case "headset":
      return [
        "",
        line("M14 50C12 22 28 8 50 8s38 14 36 42", 5) +
          box(7, 43, 12, 21, 6, INK) +
          box(81, 43, 12, 21, 6, INK) +
          line("M13 62c0 12 8 17 19 17", 3.4) +
          circle(33, 79, 4, INK),
      ];
    case "tophat":
      return [
        "",
        path("M33 21V-3a3 3 0 0 1 3-3h28a3 3 0 0 1 3 3v24Z", INK) + box(33, 10, 34, 6, 0, color) + box(21, 18, 58, 7, 3.5, INK),
      ];
    case "crown":
      return ["", path("m29 24-4-22 13 10L50-3l12 15L75 2l-4 22Z", "#ffd44d", edge(2.6))];
    case "cap":
      return ["", path("M22 28C24 10 36 3 51 3s26 8 27 25Z", INK) + path("M60 22h33a4 4 0 0 1 0 8H56Z", INK)];
    case "leaf":
      return ["", path("M50 17C49 8 54-1 67-3c1 12-6 18-17 20Z", "#7fd07f", edge(2.2)) + line("M50 18c3-7 7-11 12-15", 1.8)];
    default:
      return ["", ""];
  }
}

/**
 * A voice's creature, the same as in the app, in a box of 100 by 100. The Stream Deck app draws
 * only basic SVG, so the shading does without clipping.
 */
export function creature(look: Look, color: string): string {
  const skin = shade(color, 0.5);
  const body = BODIES[look.body] ?? BODIES.blob;
  const [behind, front] = drawTop(look.top, color);
  return (
    behind +
    path(body, shade(color, 0.3)) +
    path(body, skin, 'transform="translate(1.2 .6) scale(.95)"') +
    oval(33, 25, 12, 5, "#fff", 'opacity=".34" transform="rotate(-24 33 25)"') +
    drawEyes(look.eyes, color) +
    drawMouth(look.mouth, skin) +
    front
  );
}
