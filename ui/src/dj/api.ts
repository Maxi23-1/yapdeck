// The decks, as the Rust side sees them. See `crates/dj/src/rig.rs` and `app/src/dj.rs`.

import type { Draft, Id, SoundHit } from "../lib/api";

export type Side = 0 | 1;

/** Voice, drums, bass and the rest, in the order in which the Rust side numbers them. */
export const PARTS = ["voice", "drums", "bass", "rest"] as const;
export const EFFECTS = ["echo", "reverb", "flanger", "phaser", "crush", "gate"] as const;
export const STYLES = ["smooth", "filter", "singer", "echo", "riser", "brake", "spin", "cut", "fade"] as const;
export type EffectName = (typeof EFFECTS)[number];
export type Style = (typeof STYLES)[number];

/** 0 is C, 11 is B. */
export interface SongKey {
  tonic: number;
  minor: boolean;
}

export interface DjSong {
  id: Id;
  title: string;
  artist: string | null;
  place: { type: "sound"; id: Id } | { type: "file"; path: string } | { type: "own"; ext: string };
  source: { id: string; url: string; author: string | null } | null;
  duration: number;
  /** Milliseconds since 1970. */
  added: number;
  /** 0 until somebody has listened to it. */
  heard: number;
  bpm: number;
  key: SongKey | null;
  /** How sure it is about the beats, 0 to 1. */
  sure: number;
  energy: number;
  cues: (number | null)[];
  split: boolean;
  broken: boolean;
}

export interface Crate {
  songs: DjSong[];
  queue: Id[];
  endless: boolean;
  toOthers: boolean;
}

export interface Section {
  from: number;
  to: number;
  energy: number;
  voice: number;
  label: "intro" | "verse" | "build" | "peak" | "break" | "outro";
}

/** Everything that is known about a song. */
export interface Sheet {
  id: Id;
  duration: number;
  bpm: number;
  beats: number[];
  downbeat: number;
  sure: number;
  start: number;
  end: number;
  sections: Section[];
  /** Columns in a second of the wave. */
  columns: number;
}

export interface DeckState {
  track: Id | null;
  /** Seconds. */
  at: number;
  ghost: number | null;
  playing: boolean;
  touched: boolean;
  speed: number;
  tempo: number;
  bpm: number;
  beat: number;
  sync: boolean;
  lock: boolean;
  semitones: number;
  cue: number;
  cues: (number | null)[];
  looped: [number, number] | null;
  loopBeats: number;
  volume: number;
  bands: [number, number, number];
  sweep: number;
  parts: [number, number, number, number];
  trim: number;
  preview: boolean;
  /** On or off, and how much, in the order of {@link EFFECTS}. */
  effects: [boolean, number][];
  effectBeats: number;
  level: number;
  split: boolean;
  grid: number;
}

export interface DjState {
  decks: [DeckState, DeckState];
  /** Seconds until the moment that is shown is heard. */
  late: number;
  fader: number;
  sharp: boolean;
  master: number;
  level: number;
  quantize: boolean;
  blend: { style: Style; from: Side; at: number; wait: number; beats: number } | null;
  auto: { on: boolean; highlights: boolean; style: Style | null; wants: Side | null; leaves: number | null };
  tension: number | null;
  pads: Id[];
  toOthers: boolean;
  muted: boolean;
  /** Seconds since recording began. */
  recording: number | null;
}

export type Action =
  | { do: "play" | "pause" | "toggle" | "matchKey" | "touch" | "brake" | "spin" | "unload"; deck: Side }
  | { do: "cue"; deck: Side; down: boolean }
  | { do: "hot" | "clearHot"; deck: Side; index: number }
  | { do: "sync" | "lock" | "preview"; deck: Side; on: boolean }
  | { do: "tempo" | "volume" | "sweep" | "trim"; deck: Side; value: number }
  | { do: "pitch"; deck: Side; semitones: number }
  | { do: "bend" | "drag" | "shiftGrid"; deck: Side; by: number }
  | { do: "seek"; deck: Side; at: number }
  | { do: "skip" | "loopSize" | "effectBeats" | "turnGrid"; deck: Side; beats: number }
  | { do: "loop" | "roll"; deck: Side; beats: number | null }
  | { do: "letGo"; deck: Side; slip: boolean }
  | { do: "paceGrid"; deck: Side; twice: boolean }
  | { do: "effect"; deck: Side; effect: EffectName; on: boolean | null; amount: number | null }
  | { do: "band"; deck: Side; band: number; value: number }
  | { do: "part"; deck: Side; part: number; value: number }
  | { do: "fader" | "master"; value: number }
  | { do: "sharp" | "quantize" | "auto" | "highlights"; on: boolean }
  | { do: "mix"; style: Style | null; beats: number | null }
  | { do: "autoStyle"; style: Style | null }
  | { do: "drop"; down: boolean }
  | { do: "cancelMix" | "stopPads" | "calm" };

/** What a mashup should be like. */
export interface Wish {
  seed: number;
  /** 0 is safe, 1 is wild. */
  chaos: number;
  /** Who sings first. Null: whatever fits best. */
  firstVoice: Side | null;
}

export interface MashupPart {
  kind: "intro" | "tease" | "verse" | "build" | "drop" | "break" | "final" | "outro";
  /** Seconds. */
  from: number;
  to: number;
  /** Whose voice and whose music, if any. */
  voice: Side | null;
  music: Side | null;
}

export interface Mashup {
  id: Id;
  songs: [Id, Id];
  duration: number;
  bpm: number;
  /** How well the songs go together, 0 to 1. */
  verdict: number;
  /** Why, and what to know about it. */
  notes: MashupNote[];
  parts: MashupPart[];
  wish: Wish;
}

export type MashupNote =
  | "tempoClose" | "tempoDouble" | "tempoFar" | "keysFit" | "keysTuned" | "keysClash" | "bothSing" | "oneSings" | "nobodySings"
  | "noParts" | "unsureBeat" | "shortSong" | "leftOut" | "farTempo";

/** What things are called in the sound editor. */
export interface MashupNames {
  title: string;
  /** Voice, drums, bass, the rest, the whole song, and effects. */
  parts: string[];
  kinds: Record<string, string>;
}

export type MashupStep = "listen" | "split" | "plan" | "render";

export interface DjCommands {
  /** Takes up to a few minutes when the songs have to be split first. Null if it was cancelled. */
  dj_mashup: [{ songs: [Id, Id]; wish: Wish; split: boolean }, Mashup | null];
  dj_cancel_mashup: [{}, void];
  /** Plays as the sound "mashup". */
  dj_play_mashup: [{ at: number; toOthers: boolean }, void];
  /** Opens it in the sound editor, with a track for each voice and each instrument. */
  dj_edit_mashup: [{ names: MashupNames }, unknown];
  dj_export_mashup: [{ path: string }, void];
  /** As a song for the decks. */
  dj_keep_mashup: [{ title: string }, DjSong];
  /** As a sound that can be tried, added or edited. */
  dj_draft_mashup: [{ title: string }, Draft];

  /** The songs and the queue. New songs are listened to from now on. */
  dj_crate: [{}, Crate];
  dj_state: [{}, DjState];
  dj: [{ action: Action }, void];
  dj_add_files: [{ paths: string[] }, DjSong[]];
  dj_add_sounds: [{ ids: Id[] }, DjSong[]];
  /** Downloads something that was found online. */
  dj_add_hit: [{ hit: SoundHit }, DjSong];
  dj_add_draft: [{ id: Id }, DjSong];
  dj_remove: [{ ids: Id[] }, void];
  dj_rename: [{ id: Id; title: string; artist: string | null }, DjSong];
  dj_set_queue: [{ queue: Id[]; endless: boolean }, void];
  /** An order in which each song goes well into the next. */
  dj_arrange: [{ ids: Id[] }, Id[]];
  /** Slow the first time. */
  dj_sheet: [{ id: Id }, Sheet];
  /** Three bytes for each column: low, middle and high frequencies. */
  dj_wave: [{ id: Id }, ArrayBuffer];
  /** Slow the first time. */
  dj_load: [{ deck: Side; id: Id }, void];
  dj_pad: [{ id: Id; onBeat: boolean }, void];
  dj_to_others: [{ on: boolean }, void];
  dj_record: [{}, void];
  /** How long the recording is, in seconds. */
  dj_stop_recording: [{}, number];
  /** Writes the last recording. The extension decides the format: mp3 or wav. */
  dj_export: [{ path: string }, void];
  /** The last recording as a sound that can be tried, added or edited. */
  dj_draft: [{ title: string }, Draft];
  /** Whether what splits songs has been downloaded. */
  dj_stems_ready: [{}, boolean];
  dj_install_stems: [{}, void];
  /** Takes about a minute. False if it was cancelled. */
  dj_split: [{ id: Id }, boolean];
  dj_cancel_split: [{ id: Id }, void];
}

export interface DjEvents {
  djSong: DjSong;
  /** Songs that still wait to be listened to. */
  djListening: { left: number };
  djQueue: Id[];
  djPlaying: boolean;
  djMashup: { step: MashupStep; progress: number };
  /** How far a song has been split, or null when that is over. */
  djSplit: { id: Id; progress: number | null };
  /** How much of what splits songs was downloaded, 0 to 1. */
  djStems: number;
}
