// Two to four songs become one. What was made stays until something else is made or it is taken away.

import type { Id } from "../lib/api";
import { call } from "../lib/bridge";
import { t } from "../lib/i18n.svelte";
import { attempt, toast } from "../lib/state.svelte";
import { decks } from "./decks.svelte";
import { news, take } from "./news.svelte";
import type { DjSong, Mashup, Preset, Wish } from "./api";

export const MOST = 4;

export type Choices = Omit<Wish, "seed" | "preset">;
/** Everything as the preset says. */
export const untouched = (): Choices => ({
  chaos: null, voices: null, lead: null, beat: null, muted: [], seconds: null, energy: null, tempo: null, drops: null, dropKind: null, effects: null,
});

export const mash = $state({
  songs: [] as Id[],
  preset: "auto" as Preset,
  choices: untouched(),
  /** Looking at the settings although there is a result. */
  changing: false,
  /** Asks for the download without which a mashup is only half as good. */
  asking: false,
  /** Seconds that it will take, more or less. */
  guess: null as number | null,
  /** Taken away, but not deleted yet. */
  dropped: null as Id | null,
  /** Kept somewhere, so nothing is lost with it. */
  saved: null as Id | null,
});

/** What there is to see, unless it was taken away. */
export const made = (): Mashup | null => (news.state.made && news.state.made.id !== mash.dropped ? news.state.made : null);

const seed = () => Math.floor(Math.random() * 2 ** 31);

/** `split` is null until it is known whether songs can be taken apart. */
export async function make(split: boolean | null = null) {
  if (mash.songs.length < 2 || news.state.making) return;
  const songs = [...mash.songs];
  if (split === null) {
    split = (await attempt(call("dj_stems_ready"))) ?? false;
    if (!split && songs.some((id) => !decks.byId.get(id)?.split)) {
      mash.asking = true;
      return;
    }
  }
  forgetNow();
  mash.asking = false;
  mash.changing = false;
  const wish: Wish = { seed: seed(), preset: mash.preset, ...($state.snapshot(mash.choices) as Choices) };
  // Shown at once. The first report takes over.
  take({ making: { place: "dj", songs, wish, step: "listen", progress: 0, left: mash.guess }, made: news.state.made, failed: null });
  const asked = await attempt(call("dj_mashup", { songs, wish, split }).then(() => true));
  if (!asked) take({ ...news.state, making: null });
}

export const play = (at: number) => attempt(call("dj_play_mashup", { at }));
export const pause = (paused: boolean) => attempt(call("dj_pause_mashup", { paused }));

export function stopMaking() {
  take({ ...news.state, making: null });
  attempt(call("dj_cancel_mashup"));
  toast(t("dj.mash.stopped"));
}

// Taking it away. It is only deleted when nobody wants it back.

const REGRET = 7000;
let forgetting: ReturnType<typeof setTimeout> | undefined;

function forgetNow() {
  if (!forgetting) return;
  clearTimeout(forgetting);
  forgetting = undefined;
  mash.dropped = null;
  take({ making: null, made: null, failed: null });
  return call("dj_forget_mashup").catch(() => {});
}

/** `songs` are those from before, for the way back. */
export function forget(songs: Id[] = [...mash.songs]) {
  const gone = made();
  mash.changing = false;
  if (!gone) return;
  mash.dropped = gone.id;
  attempt(call("dj_stop_mashup"));
  clearTimeout(forgetting);
  forgetting = setTimeout(forgetNow, REGRET);
  if (mash.saved === gone.id) return;
  const undo = () => {
    if (mash.dropped !== gone.id) return;
    clearTimeout(forgetting);
    forgetting = undefined;
    mash.dropped = null;
    mash.songs = songs;
  };
  toast(t("dj.mash.gone"), { action: { label: t("action.undo"), run: undo } });
}

/** From the beginning, without any songs. */
export function restart() {
  forget();
  mash.songs = [];
  mash.preset = "auto";
  mash.choices = untouched();
}

// Songs

/** Songs are places in the list, so choices about one of them move with it, or go with it. */
export function without(choices: Choices, gone: number): Choices {
  const moved = (place: number | null) => (place === null || place === gone ? null : place > gone ? place - 1 : place);
  return { ...choices, lead: moved(choices.lead), beat: moved(choices.beat), muted: choices.muted.filter((place) => place !== gone).map((place) => moved(place)!) };
}

function change(songs: Id[]) {
  const before = [...mash.songs];
  mash.songs = songs;
  if (news.state.making) stopMaking();
  forget(before);
}

export function out(id: Id) {
  const place = mash.songs.indexOf(id);
  if (place < 0) return;
  mash.choices = without(mash.choices, place);
  change(mash.songs.filter((song) => song !== id));
}

/** The songs are deleted, and with them what was made of them. */
export function lose(ids: Id[]) {
  if (!mash.songs.some((song) => ids.includes(song))) return;
  mash.songs = mash.songs.filter((song) => !ids.includes(song));
  mash.choices = untouched();
  mash.changing = false;
  take({ making: null, made: null, failed: null });
}

/** Into an empty place, or instead of the song at this one. */
export function put(id: Id, place = mash.songs.length) {
  if (mash.songs.includes(id)) return;
  if (place >= MOST) return toast(t("dj.mash.full"));
  // Somebody new is here to be heard as well.
  if (mash.choices.voices === "one") mash.choices = { ...mash.choices, voices: null, lead: null };
  change(place < mash.songs.length ? mash.songs.with(place, id) : [...mash.songs, id]);
}

export const toggle = (id: Id) => (mash.songs.includes(id) ? out(id) : put(id));

let asked = 0;
/** How long it would take, once the songs stay the same for a moment. */
export async function guess(songs: Id[], length: number | null) {
  const mine = ++asked;
  if (songs.length < 2) return void (mash.guess = null);
  await new Promise((done) => setTimeout(done, 150));
  if (mine !== asked) return;
  const split = await call("dj_stems_ready").catch(() => false);
  const seconds = await call("dj_mashup_time", { songs, split, seconds: length }).catch(() => null);
  if (mine === asked) mash.guess = seconds;
}

/** After the page was away: the songs of what is being made, or of what there is. */
export function recall() {
  const { making } = news.state;
  const now = making ?? made();
  if (!now || mash.songs.length) return;
  mash.songs = [...now.songs];
  const { seed: _, preset, ...choices } = now.wish;
  mash.preset = preset;
  mash.choices = { ...untouched(), ...choices };
}

/** The beginning of the first name and the end of the last. */
export function silly(songs: Pick<DjSong, "title">[]): string {
  const words = (title: string) => title.replace(/[([].*?[)\]]| \| .*/g, "").split(/\s+/).filter(Boolean);
  const [first, last] = [words(songs[0]?.title ?? ""), words(songs.at(-1)?.title ?? "")];
  const half = first.slice(0, Math.max(1, Math.ceil(first.length / 2)));
  return [...half, ...last.slice(Math.min(last.length - 1, Math.floor(last.length / 2)))].join(" ");
}
