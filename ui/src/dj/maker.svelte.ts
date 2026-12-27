// Two songs become one. What was made stays until something else is made.

import type { Id } from "../lib/api";
import { call, listen } from "../lib/bridge";
import { app, attempt } from "../lib/state.svelte";
import { decks } from "./decks.svelte";
import type { DjSong, Mashup, MashupStep, Side, Wish } from "./api";

/** What playback calls it. */
export const MASHUP = "mashup";

export const mash = $state({
  songs: [null, null] as [Id | null, Id | null],
  chaos: 0.5,
  working: null as { step: MashupStep; progress: number } | null,
  made: null as Mashup | null,
  /** Asks for the download without which a mashup is only half as good. */
  asking: false,
});

listen("djMashup", (news) => {
  if (mash.working) mash.working = news;
});

const seed = () => Math.floor(Math.random() * 2 ** 31);

/** `split` is null until it is known whether songs can be taken apart. */
export async function make(change: Partial<Wish> = {}, split: boolean | null = null) {
  const [a, b] = mash.songs;
  if (!a || !b || mash.working) return;
  if (split === null) {
    split = (await attempt(call("dj_stems_ready"))) ?? false;
    if (!split) {
      mash.asking = true;
      return;
    }
  }
  mash.asking = false;
  mash.working = { step: "listen", progress: 0 };
  const wish: Wish = { seed: seed(), chaos: mash.chaos, firstVoice: null, ...change };
  const made = await attempt(call("dj_mashup", { songs: [a, b], wish, split }));
  mash.working = null;
  if (made) {
    mash.made = made;
    play(0);
  }
}

export const play = (at: number, toOthers = decks.state.toOthers) => attempt(call("dj_play_mashup", { at, toOthers }));

/** Others begin or cease to hear it while it plays. */
export function share(toOthers: boolean) {
  const playing = app.playing.find((item) => item.sound === MASHUP && !item.paused);
  if (playing) play(playing.position, toOthers);
}

export const swap = () => {
  const first = mash.made?.parts.find((part) => part.voice !== null)?.voice;
  make({ firstVoice: first === 0 ? 1 : 0, seed: mash.made?.wish.seed });
};

/** The place that a clicked song goes to: the first empty one, or the second. */
export function put(id: Id, side: Side = mash.songs[0] ? 1 : 0) {
  if (mash.songs[side === 0 ? 1 : 0] === id) mash.songs = [null, null];
  mash.songs[side] = id;
}

/** The beginning of one name and the end of the other. */
export function silly(a: DjSong, b: DjSong): string {
  const words = (title: string) => title.replace(/[([].*?[)\]]| \| .*/g, "").split(/\s+/).filter(Boolean);
  const [first, last] = [words(a.title), words(b.title)];
  const half = first.slice(0, Math.max(1, Math.ceil(first.length / 2)));
  return [...half, ...last.slice(Math.min(last.length - 1, Math.floor(last.length / 2)))].join(" ");
}
