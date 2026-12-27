// What the DJ page knows about the decks and the songs.

import { SvelteMap } from "svelte/reactivity";
import type { Id } from "../lib/api";
import { call, listen } from "../lib/bridge";
import { t } from "../lib/i18n.svelte";
import { PALETTE } from "../lib/palette";
import { attempt, toast } from "../lib/state.svelte";
import type { Action, DeckState, DjSong, DjState, Sheet, Side, SongKey, Style } from "./api";

/** One warm and one cool. Everything of a deck has its colour. */
export const COLORS = [PALETTE[1], PALETTE[7]] as const;
export const LETTERS = ["A", "B"] as const;
export const SIDES: Side[] = [0, 1];

const deck = (): DeckState => ({
  track: null, at: 0, ghost: null, playing: false, touched: false, speed: 0, tempo: 1, bpm: 0, beat: 0, sync: true, lock: true,
  semitones: 0, cue: 0, cues: Array(8).fill(null), looped: null, loopBeats: 4, volume: 1, bands: [1, 1, 1], sweep: 0,
  parts: [1, 1, 1, 1], trim: 1, preview: false, effects: Array.from({ length: 6 }, () => [false, 0.5]), effectBeats: 1, level: 0,
  split: false, grid: 0,
});

export const emptyState = (): DjState => ({
  decks: [deck(), deck()], late: 0, fader: 0.5, sharp: false, master: 1, level: 0, quantize: true, blend: null,
  auto: { on: false, highlights: false, style: null, wants: null, leaves: null }, tension: null, pads: [], toOthers: false,
  muted: false, recording: null,
});

/** Where a song is right now. Runs on between two reports, so that the wave moves smoothly. */
export class Clock {
  #at = 0;
  #speed = 0;
  #time = 0;
  #looped: [number, number] | null = null;
  #track: Id | null = null;

  follow({ at, speed, playing, touched, looped, track }: DeckState, late: number, time: number) {
    const moving = playing || touched;
    const heard = at - (moving ? late * speed : 0);
    const expected = this.now(time);
    const off = heard - expected;
    // Reports arrive a little early or late. A real jump is larger than that.
    const smooth = moving && track === this.#track && !touched && Math.abs(off) < 0.06;
    this.#at = smooth ? expected + off * 0.12 : heard;
    this.#speed = moving ? speed : 0;
    this.#time = time;
    this.#looped = looped;
    this.#track = track;
  }

  now(time = performance.now()): number {
    const at = this.#at + (this.#speed * (time - this.#time)) / 1000;
    const loop = this.#looped;
    if (!loop || at < loop[1] || this.#at >= loop[1]) return at;
    return loop[0] + ((at - loop[0]) % (loop[1] - loop[0]));
  }
}

export interface Picture {
  sheet: Sheet;
  wave: Uint8Array;
}

type Dragged = { id: Id; title: string; x: number; y: number; over: Side | "queue" | null };

class Decks {
  songs = $state.raw<DjSong[]>([]);
  queue = $state.raw<Id[]>([]);
  endless = $state(false);
  state = $state.raw<DjState>(emptyState());
  /** Songs on their way to a deck. */
  loading = $state<[Id | null, Id | null]>([null, null]);
  /** Songs that still wait to be listened to. */
  waiting = $state(0);
  pictures = new SvelteMap<Id, Picture>();
  clocks = [new Clock(), new Clock()] as const;
  /** Every control, or only what is needed to have fun. */
  full = $state(localStorage.getItem("dj.full") === "1");
  /** Seconds of music across the window. */
  span = $state(Number(localStorage.getItem("dj.span")) || 9);
  /** What the button does. Null chooses each time. */
  style = $state<Style | null>(null);
  /** A song that is being dragged to a deck or into the queue. */
  dragged = $state<Dragged | null>(null);
  picked = $state<Id | null>(null);
  ready = $state(false);
  /** Making a new song out of two, instead of playing them. */
  mashing = $state(false);

  byId = $derived(new Map(this.songs.map((song) => [song.id, song])));
  on = $derived(this.state.decks.map((deck) => (deck.track ? this.byId.get(deck.track) : undefined)));
  /** The deck that everybody hears most. */
  front = $derived<Side>(front(this.state));
  playing = $derived(this.state.decks.some((deck) => deck.playing));

  setFull(full: boolean) {
    this.full = full;
    localStorage.setItem("dj.full", full ? "1" : "0");
  }

  setSpan(span: number) {
    this.span = Math.min(40, Math.max(2.5, span));
    localStorage.setItem("dj.span", String(this.span));
  }
}

function front({ decks: [a, b], fader }: DjState): Side {
  if (a.playing !== b.playing) return a.playing ? 0 : 1;
  return fader > 0.5 ? 1 : 0;
}

export const decks = new Decks();

/** Runs an action now. What it changed is asked for right after. */
export function act(action: Action) {
  call("dj", { action }).catch(() => {});
  soon();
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
    decks.state = next;
  } catch {
    // The next one tries again.
  }
  asking = false;
  if (!watchers || document.hidden) return;
  const { decks: both, level, tension } = decks.state;
  const busy = both.some((deck) => deck.playing || deck.touched) || level > 0.001 || tension !== null;
  timer = setTimeout(ask, busy ? 33 : 200);
}

/** Keeps everything up to date for as long as the page is open. Returns the undo. */
export function watch(): () => void {
  watchers++;
  const undo = [
    listen("djSong", replace),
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
  if (decks.pictures.has(id) || asked.has(id)) return;
  asked.add(id);
  try {
    const sheet = await call("dj_sheet", { id });
    const wave = new Uint8Array(await call("dj_wave", { id }));
    decks.pictures.set(id, { sheet, wave });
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

/** The deck for the next song: one that is empty or silent. */
export function freeSide(): Side | null {
  const [a, b] = decks.state.decks;
  if (!a.playing && !a.track) return 0;
  if (!b.playing && !b.track) return 1;
  if (a.playing && b.playing) return null;
  if (!a.playing && !b.playing) return decks.front === 0 ? 1 : 0;
  return a.playing ? 1 : 0;
}

export async function load(side: Side | null, id: Id, sure = false) {
  if (side === null) return toast(t("dj.bothBusy"));
  if (decks.state.decks[side].playing && !sure) {
    toast(t("dj.deckBusy"), { action: { label: t("dj.loadAnyway"), run: () => load(side, id, true) } });
    return;
  }
  decks.loading[side] = id;
  show(id);
  await attempt(call("dj_load", { deck: side, id }));
  if (decks.loading[side] === id) decks.loading[side] = null;
  soon();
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

// Keys

const WHEEL = (key: SongKey) => (((key.minor ? key.tonic + 3 : key.tonic) * 7 + 7) % 12) + 1;

/** The way DJs write keys: neighbours on the wheel go together. */
export const keyName = (key: SongKey) => `${WHEEL(key)}${key.minor ? "A" : "B"}`;

const NOTES = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
export const noteName = (key: SongKey) => `${NOTES[key.tonic]}${key.minor ? "m" : ""}`;

export const shifted = (key: SongKey, semitones: number): SongKey => ({ ...key, tonic: (((key.tonic + Math.round(semitones)) % 12) + 12) % 12 });

/** The same key has the same colour everywhere, and neighbours have similar ones. */
export const keyColor = (key: SongKey) => PALETTE[(WHEEL(key) + 10) % 12] === "#dccfb8" ? "#e9a0c9" : PALETTE[(WHEEL(key) + 10) % 12];

export type Match = "great" | "good" | "far";

/** How well a song goes with the one that plays. */
export function match(song: DjSong, playing: DjSong | undefined, state: Pick<DeckState, "bpm" | "tempo" | "semitones">): Match | null {
  if (!playing || playing.id === song.id || !song.bpm || !playing.bpm) return null;
  const pace = state.bpm * state.tempo || playing.bpm;
  const octaves = Math.log2(song.bpm / pace);
  const strain = Math.abs(2 ** (octaves - Math.round(octaves)) - 1);
  let gap = 1;
  if (song.key && playing.key) {
    const [a, b] = [shifted(playing.key, state.semitones), song.key];
    const steps = Math.abs(WHEEL(a) - WHEEL(b));
    gap = Math.min(steps, 12 - steps) + (a.minor === b.minor ? 0 : 0.5);
  }
  if (strain <= 0.06 && gap <= 1) return "great";
  if (strain <= 0.1 && gap <= 2.5) return "good";
  return "far";
}
