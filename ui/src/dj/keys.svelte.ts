// The keyboard as a DJ controller. Keys are places on the board, not letters, so it feels the same
// on every layout, and the screen shows what is printed on the user's own keys.

import { app } from "../lib/state.svelte";
import type { Side } from "./api";
import { act, decks, freeSide, load } from "./decks.svelte";

type Run = (down: boolean) => void;

/** For each deck: play, cue, sync, loop, echo, roll, brake, spin, back, ahead, bass, voice. */
const LAYOUT: [Record<string, string>, Record<string, string>] = [
  { play: "KeyA", cue: "KeyS", sync: "KeyD", loop: "KeyF", echo: "KeyQ", roll: "KeyW", brake: "KeyE", spin: "KeyR", back: "KeyZ", ahead: "KeyX", bass: "KeyC", voice: "KeyV", hot: "Digit1 Digit2 Digit3 Digit4" },
  { play: "KeyL", cue: "KeyK", sync: "KeyJ", loop: "KeyH", echo: "KeyP", roll: "KeyO", brake: "KeyI", spin: "KeyU", back: "Comma", ahead: "Period", bass: "KeyM", voice: "KeyN", hot: "Digit7 Digit8 Digit9 Digit0" },
];

const actions: Record<string, { code: string; run: Run }> = {};
const add = (name: string, code: string, run: Run) => (actions[name] = { code, run });
const once = (work: () => void): Run => (down) => down && work();
const toFull = (value: number) => (value > 0.02 ? 0 : 1);

for (const side of [0, 1] as Side[]) {
  const keys = LAYOUT[side];
  const deck = () => decks.state.decks[side];
  add(`play${side}`, keys.play, once(() => act({ do: "toggle", deck: side })));
  add(`cue${side}`, keys.cue, (down) => act({ do: "cue", deck: side, down }));
  add(`sync${side}`, keys.sync, once(() => act({ do: "sync", deck: side, on: !deck().sync })));
  add(`loop${side}`, keys.loop, once(() => act({ do: "loop", deck: side, beats: deck().looped ? null : deck().loopBeats })));
  add(`echo${side}`, keys.echo, (on) => act({ do: "effect", deck: side, effect: "echo", on, amount: null }));
  add(`roll${side}`, keys.roll, (down) => act({ do: "roll", deck: side, beats: down ? 0.5 : null }));
  add(`brake${side}`, keys.brake, once(() => act({ do: "brake", deck: side })));
  add(`spin${side}`, keys.spin, once(() => act({ do: "spin", deck: side })));
  add(`back${side}`, keys.back, once(() => act({ do: "skip", deck: side, beats: -4 })));
  add(`ahead${side}`, keys.ahead, once(() => act({ do: "skip", deck: side, beats: 4 })));
  add(`bass${side}`, keys.bass, once(() => act({ do: "band", deck: side, band: 0, value: toFull(deck().bands[0]) })));
  add(`voice${side}`, keys.voice, once(() => act({ do: "part", deck: side, part: 0, value: toFull(deck().parts[0]) })));
  keys.hot.split(" ").forEach((code, index) => add(`hot${side}${index}`, code, once(() => act({ do: "hot", deck: side, index }))));
}
const slide = (by: number) => act({ do: "fader", value: Math.min(1, Math.max(0, decks.state.fader + by)) });
add("mix", "Space", once(() => act({ do: "mix", style: decks.style, beats: null })));
add("drop", "KeyB", (down) => act({ do: "drop", down }));
add("left", "ArrowLeft", (down) => down && slide(-0.1));
add("right", "ArrowRight", (down) => down && slide(0.1));
add("calm", "Escape", once(() => act({ do: "calm" })));
add("load", "Enter", once(() => decks.picked && load(freeSide(), decks.picked)));

const byCode = new Map(Object.entries(actions).map(([name, action]) => [action.code, { name, ...action }]));
const SYMBOLS: Record<string, string> = { Space: "␣", ArrowLeft: "←", ArrowRight: "→", Escape: "Esc", Enter: "↵", Comma: ",", Period: "." };

let printed = $state.raw<Map<string, string>>(new Map());
let shown = $state(false);
let pinned = $state(false);

/** What is printed on the key of an action, while the keys are being shown. */
export function hint(name: string): string {
  const code = actions[name]?.code;
  if (!code || !(shown || pinned)) return "";
  return SYMBOLS[code] ?? printed.get(code)?.toUpperCase() ?? code.replace(/^(Key|Digit)/, "");
}

export const areKeysShown = () => pinned;
export const showKeys = (on: boolean) => (pinned = on);

const isTyping = (target: EventTarget | null) => target instanceof HTMLElement && !!target.closest("input:not([type=range]), textarea, [contenteditable], dialog, [role=menu]");

/** Listens for as long as the page is open. Returns the undo. */
export function listenToKeys(): () => void {
  const held = new Set<string>();
  (navigator as unknown as { keyboard?: { getLayoutMap(): Promise<Map<string, string>> } }).keyboard
    ?.getLayoutMap()
    .then((map) => (printed = map))
    .catch(() => {});

  const down = (event: KeyboardEvent) => {
    if (event.key === "Alt") {
      shown = true;
      event.preventDefault();
      return;
    }
    if (event.ctrlKey || event.metaKey || event.altKey || app.sheet || isTyping(event.target)) return;
    const action = byCode.get(event.code);
    if (!action) return;
    // Moving through a list or pressing a focused button keeps its usual meaning.
    const target = event.target as HTMLElement;
    if (event.code === "Enter" && target.closest?.("button, a")) return;
    if (event.code.startsWith("Arrow") && target.closest?.("[role=slider], input, [role=listbox]")) return;
    event.preventDefault();
    if (event.repeat && !event.code.startsWith("Arrow")) return;
    held.add(event.code);
    action.run(true);
  };
  const up = (event: KeyboardEvent) => {
    if (event.key === "Alt") shown = false;
    if (!held.delete(event.code)) return;
    event.preventDefault();
    byCode.get(event.code)?.run(false);
  };
  const letGo = () => {
    shown = false;
    for (const code of held) byCode.get(code)?.run(false);
    held.clear();
  };
  addEventListener("keydown", down);
  addEventListener("keyup", up);
  addEventListener("blur", letGo);
  return () => {
    letGo();
    removeEventListener("keydown", down);
    removeEventListener("keyup", up);
    removeEventListener("blur", letGo);
  };
}
