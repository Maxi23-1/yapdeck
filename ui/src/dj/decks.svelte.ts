// What the DJ page knows about the decks and the songs.

import { SvelteMap } from "svelte/reactivity";
import type { EffectConfig, Id } from "../lib/api";
import { call, listen } from "../lib/bridge";
import { t } from "../lib/i18n.svelte";
import { PALETTE } from "../lib/palette";
import { attempt, stopSound, toast } from "../lib/state.svelte";
import type { Action, DeckState, DjSong, DjState, DropKind, Sheet, Side, Style } from "./api";
import { Clock } from "./clock";
import { wake } from "./frames";
import { Hand } from "./hand";
import { news } from "./news.svelte";
import { ALL, front, nextDeck } from "./rules";

/** Everything of a deck has its colour, far enough from the others to be told apart at a glance. */
export const COLORS = [PALETTE[1], PALETTE[7], PALETTE[4], PALETTE[9]] as const;

const deck = (): DeckState => ({
  track: null, at: 0, ghost: null, playing: false, touched: false, speed: 0, tempo: 1, bpm: 0, beat: 0, sync: true, lock: true,
  semitones: 0, cue: 0, cues: Array(8).fill(null), looped: null, loopBeats: 4, volume: 1, bands: [1, 1, 1], sweep: 0,
  parts: [1, 1, 1, 1], trim: 1, preview: false, effects: Array.from({ length: 6 }, () => [false, 0.5]), effectBeats: 1, level: 0,
  split: false, grid: 0, look: null, chain: false,
});

const emptyState = (): DjState => ({
  decks: [deck(), deck(), deck(), deck()], count: 2, late: 0, fader: 0.5, sharp: false, master: 1, level: 0, quantize: true, blend: null,
  auto: { on: false, highlights: false, style: null, wants: null, leaves: null }, tension: null, landing: null, dropKind: "riser", weave: null, mashup: null, pads: [], toOthers: false,
  muted: false, recording: null,
});

export interface Picture {
  sheet: Sheet;
  wave: Uint8Array;
  /** Of which recording it is, see `DjSong.take`. */
  take: number;
}

type Dragged = { id: Id; title: string; x: number; y: number; over: Side | "queue" | null };

class Decks {
  songs = $state.raw<DjSong[]>([]);
  queue = $state.raw<Id[]>([]);
  endless = $state(false);
  state = $state.raw<DjState>(emptyState());
  /** Songs on their way to a deck. */
  loading = $state<(Id | null)[]>([null, null, null, null]);
  /** Songs that still wait to be listened to. */
  waiting = $state(0);
  pictures = new SvelteMap<Id, Picture>();
  clocks = ALL.map(() => new Clock());
  /** Where the finished mashup is. */
  tune = new Clock();
  /** Every control, or only what is needed to have fun. */
  full = $state(localStorage.getItem("dj.full") === "1");
  /** The songs and sounds below the decks are out of the way. */
  tucked = $state(localStorage.getItem("dj.tucked") === "1");
  /** Seconds of music across the window. */
  span = $state(Number(localStorage.getItem("dj.span")) || 9);
  /** What the button does. Null chooses each time. */
  style = $state<Style | null>(null);
  /** What the next drop is like. Null is the one of the last time. */
  drop = $state<DropKind | null>(null);
  /** The deck that was chosen to come next. Null leaves it to the app. */
  target = $state<Side | null>(null);
  /** The decks that the keyboard plays, on the left and on the right. */
  hands = $state<[Side, Side]>([0, 1]);
  /** A song that is being dragged to a deck or into the queue. */
  dragged = $state<Dragged | null>(null);
  picked = $state<Id | null>(null);
  ready = $state(false);
  /** The song of the list that is listened to, only in the headphones. */
  heard = $state<Id | null>(null);
  /** Effects of one's own on each deck. The decks only tell whether there are any. */
  chains = $state.raw<EffectConfig[][]>(JSON.parse(sessionStorage.getItem("dj.chains") ?? "[[],[],[],[]]"));

  byId = $derived(new Map(this.songs.map((song) => [song.id, song])));
  on = $derived(this.state.decks.map((deck) => (deck.track ? this.byId.get(deck.track) : undefined)));
  /** The deck that everybody hears most. */
  front = $derived<Side>(front(this.state));
  sides = $derived<readonly Side[]>(ALL.slice(0, this.state.count));
  next = $derived<Side | null>(nextDeck(this.state, this.target, this.on));
  playing = $derived(this.state.decks.some((deck) => deck.playing));

  get mashing() {
    return news.mashing;
  }

  showMashup() {
    news.show(true);
  }

  setCount(count: 2 | 4) {
    localStorage.setItem("dj.count", String(count));
    if (count === 2) {
      this.target = null;
      this.hands = [0, 1];
    }
    this.state = { ...this.state, count };
    act({ do: "decks", count });
  }

  setFull(full: boolean) {
    news.show(false);
    this.full = full;
    localStorage.setItem("dj.full", full ? "1" : "0");
  }

  tuck(tucked: boolean) {
    this.tucked = tucked;
    localStorage.setItem("dj.tucked", tucked ? "1" : "0");
  }

  setSpan(span: number) {
    this.span = Math.min(40, Math.max(2.5, span));
    localStorage.setItem("dj.span", String(this.span));
  }
}

export const decks = new Decks();

/** Runs an action now. What it changed is asked for right after. */
export function act(action: Action) {
  call("dj", { action }).catch(() => {});
  soon();
}

let sending: ReturnType<typeof setTimeout> | undefined;
const unsent = new Set<Side>();

/** Effects of one's own, heard while they are still being set. */
export function setChain(side: Side, chain: EffectConfig[]) {
  decks.chains = decks.chains.with(side, chain);
  sessionStorage.setItem("dj.chains", JSON.stringify(decks.chains));
  unsent.add(side);
  sending ??= setTimeout(() => {
    sending = undefined;
    for (const deck of unsent) call("dj_effects", { deck, effects: decks.chains[deck] }).catch(() => {});
    unsent.clear();
    soon();
  }, 40);
}

/** What the button says is what happens. */
export function mix() {
  const { blend } = decks.state;
  act({ do: "mix", style: blend ? null : decks.style, beats: null, to: blend?.to ?? decks.next });
  decks.target = null;
}

// Hands on the records

/** A hand that is faster than this throws the record. Otherwise the song goes on where it would be. */
const THROW = 3;

const pushed = [0, 0, 0, 0];
let telling = 0;

function tell() {
  cancelAnimationFrame(telling);
  telling = 0;
  pushed.forEach((by, side) => {
    if (by) call("dj", { action: { do: "drag", deck: side as Side, by } }).catch(() => {});
    pushed[side] = 0;
  });
}

export function grab(side: Side): Hand {
  const clock = decks.clocks[side];
  const { playing, tempo } = decks.state.decks[side];
  const motor = playing ? tempo : 0;
  let [from, since] = [0, 0];
  return new Hand({
    hold() {
      [from, since] = [clock.now(), performance.now()];
      clock.hold(since);
      act({ do: "touch", deck: side });
      wake();
    },
    drag(seconds) {
      clock.drag(seconds);
      pushed[side] += seconds;
      telling ||= requestAnimationFrame(tell);
      wake();
    },
    letGo(speed) {
      tell();
      const slip = playing && Math.abs(speed - motor) < THROW;
      const time = performance.now();
      if (slip) clock.slip(from + ((time - since) / 1000) * motor, motor, time);
      else clock.throw(speed, motor, time);
      act({ do: "letGo", deck: side, slip });
      wake();
    },
  });
}

let timer: ReturnType<typeof setTimeout> | undefined;
let watchers = 0;
let asking = false;

function soon() {
  if (!watchers) return;
  clearTimeout(timer);
  timer = setTimeout(ask, 12);
}

async function ask() {
  clearTimeout(timer);
  if (asking || !watchers || document.hidden) return;
  asking = true;
  try {
    const next = await call("dj_state");
    const time = performance.now();
    const before = decks.state;
    next.decks.forEach((deck, side) => {
      decks.clocks[side].follow(deck, next.late, time);
      // Meters jump up at once and come down slowly.
      deck.level = Math.max(deck.level, before.decks[side].level * 0.8);
      if (deck.track && deck.track !== before.decks[side].track) show(deck.track);
      if (deck.track && deck.grid !== before.decks[side].grid && deck.track === before.decks[side].track) refresh(deck.track);
    });
    next.level = Math.max(next.level, before.level * 0.8);
    const { mashup } = next;
    decks.tune.follow({ at: mashup?.at ?? 0, speed: 1, playing: mashup?.playing ?? false, touched: false, looped: null, track: mashup ? "mashup" : null }, 0, time);
    decks.state = next;
    if (!settled) settle(next);
    wake();
  } catch {
    // The next one tries again.
  }
  asking = false;
  if (!watchers || document.hidden) return;
  const { decks: all, level, tension, mashup } = decks.state;
  const busy = all.some((deck) => deck.playing || deck.touched) || level > 0.001 || tension !== null || mashup?.playing;
  timer = setTimeout(ask, busy ? 33 : 200);
}

let settled = false;

/** As many decks as the last time. */
function settle({ count, decks: all }: DjState) {
  settled = true;
  if (count === 2 && localStorage.getItem("dj.count") === "4" && !all.some((deck) => deck.playing)) decks.setCount(4);
}

/** Keeps everything up to date for as long as the page is open. Returns the undo. */
export function watch(): () => void {
  watchers++;
  const undo = [
    listen("djSong", (song) => (replace(song), renew(song))),
    listen("djListening", ({ left }) => (decks.waiting = left)),
    listen("djQueue", (queue) => (decks.queue = queue)),
  ];
  document.addEventListener("visibilitychange", ask);
  attempt(call("dj_crate")).then((crate) => {
    if (!crate) return;
    decks.songs = crate.songs;
    decks.queue = crate.queue;
    decks.endless = crate.endless;
    decks.waiting = crate.songs.filter((song) => !song.heard && !song.broken).length;
    decks.ready = true;
    // They may have been changed in the editor meanwhile.
    crate.songs.forEach(renew);
    ask();
  });
  return () => {
    watchers--;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", ask);
    undo.forEach((off) => off.then((off) => off()));
    // Pictures of songs that are not on a deck are quick to get again.
    const kept = new Set(decks.state.decks.map((deck) => deck.track));
    for (const id of decks.pictures.keys()) if (!kept.has(id)) decks.pictures.delete(id);
  };
}

export function replace(song: DjSong) {
  decks.songs = decks.byId.has(song.id) ? decks.songs.map((old) => (old.id === song.id ? song : old)) : [...decks.songs, song];
}

/** A song that is another recording now has another wave. A deck that plays it still has the old one. */
function renew(song: DjSong) {
  const holds = decks.state.decks.filter((deck) => deck.track === song.id);
  if (song.heard && holds.length && !holds.some((deck) => deck.playing)) show(song.id);
}

export function added(songs: DjSong[]) {
  const known = decks.byId;
  const fresh = songs.filter((song) => !known.has(song.id));
  decks.songs = [...decks.songs, ...fresh];
  decks.waiting += fresh.filter((song) => !song.heard).length;
  if (songs.length) decks.picked = songs[0].id;
}

const asked = new Set<Id>();

/** Gets the wave of a song. */
export async function show(id: Id) {
  const take = decks.byId.get(id)?.take ?? 0;
  if (decks.pictures.get(id)?.take === take || asked.has(id)) return;
  asked.add(id);
  try {
    const sheet = await call("dj_sheet", { id });
    const wave = new Uint8Array(await call("dj_wave", { id }));
    decks.pictures.set(id, { sheet, wave, take });
  } catch {
    // Without a picture the deck still plays.
  }
  asked.delete(id);
}

/** After its beats were corrected. */
function refresh(id: Id) {
  setTimeout(async () => {
    const old = decks.pictures.get(id);
    const sheet = await call("dj_sheet", { id }).catch(() => null);
    if (old && sheet) decks.pictures.set(id, { ...old, sheet });
  }, 160);
}

export async function load(side: Side | null, id: Id, sure = false) {
  if (side === null) return toast(t("dj.allBusy"));
  if (decks.state.decks[side].playing && !sure) {
    toast(t("dj.deckBusy"), { action: { label: t("dj.loadAnyway"), run: () => load(side, id, true) } });
    return;
  }
  if (decks.heard === id) hush();
  decks.loading[side] = id;
  show(id);
  await attempt(call("dj_load", { deck: side, id }));
  if (decks.loading[side] === id) decks.loading[side] = null;
  soon();
}

/** What playback calls the song of the list that is listened to. */
export const LISTENED = "dj-song";

/** Listens to a song without a deck, or stops that. */
export async function listenTo(id: Id | null) {
  const again = id === decks.heard;
  hush();
  if (id === null || again) return;
  decks.heard = id;
  const works = await attempt(call("dj_listen", { id }).then(() => true));
  // Another one was asked for meanwhile, or none.
  if (decks.heard !== id) return void (decks.heard === null && stopSound(LISTENED));
  if (!works) decks.heard = null;
}

export function hush() {
  if (decks.heard === null) return;
  decks.heard = null;
  stopSound(LISTENED);
}

export function setQueue(queue: Id[], endless = decks.endless) {
  decks.queue = queue;
  decks.endless = endless;
  attempt(call("dj_set_queue", { queue, endless }));
}

export function enqueue(ids: Id[], next = false) {
  const rest = decks.queue.filter((id) => !ids.includes(id));
  setQueue(next ? [...ids, ...rest] : [...rest, ...ids]);
  toast(t("dj.queued"));
}
