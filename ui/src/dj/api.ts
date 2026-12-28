// The decks, as the Rust side sees them. See `crates/dj/src/rig.rs` and `app/src/dj.rs`.

import type { ClipEdit, Draft, EffectConfig, Id, Sound, SoundHit } from "../lib/api";

/** A, B, C and D. A and C are on the left of the crossfader, B and D on the right. */
export type Side = 0 | 1 | 2 | 3;

/** Voice, drums, bass and the rest, in the order in which the Rust side numbers them. */
export const PARTS = ["voice", "drums", "bass", "rest"] as const;
export const EFFECTS = ["echo", "reverb", "flanger", "phaser", "crush", "gate"] as const;
export const STYLES = [
  "epic", "doubledrop", "acapella", "drums", "chop", "loop", "wash", "tape",
  "smooth", "filter", "singer", "echo", "riser", "brake", "spin", "cut", "fade",
] as const;
export const DROPS = ["riser", "snare", "stutter", "vocal", "tape", "double"] as const;
export type DropKind = (typeof DROPS)[number];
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
  /** Goes up whenever it becomes another recording. */
  take: number;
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
  /** Trimmed, faster, with effects... The file stays as it was. */
  edit: ClipEdit | null;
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
  /** A ready-made look, the id of a clip preset. */
  look: string | null;
  /** Effects of one's own are on it. */
  chain: boolean;
}

export type DeckStates = [DeckState, DeckState, DeckState, DeckState];

/** Every song at once: whose voice, drums, bass and music are heard. */
export interface Weave {
  /** In the order of {@link PARTS}. Null while nobody gives it. */
  parts: [Side | null, Side | null, Side | null, Side | null];
  /** Beats until others take over. */
  left: number;
}

export interface DjState {
  decks: DeckStates;
  /** How many decks are in use. */
  count: 2 | 4;
  /** Seconds until the moment that is shown is heard. */
  late: number;
  fader: number;
  sharp: boolean;
  master: number;
  level: number;
  quantize: boolean;
  blend: { style: Style; from: Side; to: Side; at: number; wait: number; beats: number } | null;
  auto: { on: boolean; highlights: boolean; style: Style | null; wants: Side | null; leaves: number | null };
  /** How far it has built up while the drop is held, 0 to 1. */
  tension: number | null;
  /** The way back after a drop, 0 to 1. */
  landing: number | null;
  dropKind: DropKind;
  weave: Weave | null;
  /** The finished mashup, if it is on the desk. */
  mashup: { at: number; playing: boolean } | null;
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
  | { do: "sync" | "lock" | "preview" | "reverse" | "scratch"; deck: Side; on: boolean }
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
  | { do: "mix"; style: Style | null; beats: number | null; /** Null: the best deck that waits. */ to: Side | null }
  | { do: "decks"; count: 2 | 4 }
  | { do: "weave"; on: boolean }
  | { do: "autoStyle"; style: Style | null }
  | { do: "drop"; down: boolean; /** Null: like the last one. */ kind: DropKind | null }
  | { do: "cancelMix" | "stopPads" | "calm" };

export const PRESETS = ["auto", "vocal", "duel", "party", "festival", "chill", "medley", "short"] as const;
export type Preset = (typeof PRESETS)[number];
const VOICES = ["one", "turns", "together", "none"] as const;
export const PACES = ["slow", "middle", "fast"] as const;
export const WEAVES = ["always", "often", "parts"] as const;

/** What a mashup should be like. Null means what the preset says. Songs are places in the list. */
export interface Wish {
  seed: number;
  preset: Preset;
  /** 0 is safe, 1 is wild. */
  chaos: number | null;
  voices: (typeof VOICES)[number] | null;
  /** How often the songs change places. In "parts" they do so only from one part to the next. */
  weave: (typeof WEAVES)[number] | null;
  /** Whose voice is the main one. */
  lead: number | null;
  /** Who gives the beat. */
  beat: number | null;
  /** Never heard singing. */
  muted: number[];
  seconds: number | null;
  energy: number | null;
  tempo: (typeof PACES)[number] | null;
  /** 0 to 3. */
  drops: number | null;
  dropKind: DropKind | null;
  effects: number | null;
}

export interface MashupPart {
  kind: "intro" | "tease" | "verse" | "chorus" | "build" | "drop" | "break" | "duel" | "switch" | "final" | "outro";
  /** Seconds. */
  from: number;
  to: number;
  turns: MashupTurn[];
}

/** Who sings and whose drums, bass and music are heard for a while, as places in the list of songs. */
export interface MashupTurn {
  from: number;
  to: number;
  voice: number | null;
  drums: number | null;
  bass: number | null;
  music: number | null;
}

export interface Mashup {
  id: Id;
  place: MashupPlace;
  songs: Id[];
  duration: number;
  bpm: number;
  /** How well the songs go together, 0 to 1. */
  verdict: number;
  /** Why, and what to know about it. */
  notes: MashupNote[];
  parts: MashupPart[];
  wish: Wish;
}

/** Who asked for it, and shows it. */
export type MashupPlace = "dj" | "studio";

export interface Making {
  place: MashupPlace;
  songs: Id[];
  wish: Wish;
  step: MashupStep;
  /** Of all steps together, 0 to 1. Never goes back. */
  progress: number;
  /** Seconds. */
  left: number | null;
}

/** How things stand, also for a page that was away. */
export interface MashupState {
  making: Making | null;
  /** Stays, and can be played, until the next one is ready. */
  made: Mashup | null;
  /** The kind of error. */
  failed: string | null;
}

export type MashupNote =
  | "tempoClose" | "tempoDouble" | "tempoFar" | "tempoChanges" | "oneCarries" | "keysFit" | "keysTuned" | "keysClash" | "bothSing" | "oneSings" | "nobodySings"
  | "noParts" | "unsureBeat" | "shortSong" | "leftOut" | "farTempo" | "leadSilent" | "beatUnfit" | "oneVoice" | "tempoBent";

/** What things are called in the sound editor. */
export interface MashupNames {
  title: string;
  /** Voice, drums, bass, the rest, the whole song, and effects. */
  parts: string[];
  kinds: Record<string, string>;
}

export type MashupStep = "listen" | "split" | "study" | "plan" | "render";

export interface DjCommands {
  /** Returns at once, and calls off the one before. */
  dj_mashup: [{ songs: Id[]; wish: Wish; split: boolean; place?: MashupPlace }, void];
  /** Calls off what is being made, but keeps what there is. */
  dj_cancel_mashup: [{}, void];
  dj_mashup_state: [{}, MashupState];
  /** Guesses how many seconds it takes. */
  dj_mashup_time: [{ songs: Id[]; split: boolean; wish: Wish }, number];
  /** Stops it and deletes it. */
  dj_forget_mashup: [{}, void];
  /** On the desk, so whoever hears the decks hears it too. */
  dj_play_mashup: [{ at: number }, void];
  dj_pause_mashup: [{ paused: boolean }, void];
  dj_stop_mashup: [{}, void];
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
  /** Deletes everything Yapdeck has of a song, but never a file of the user's own. */
  dj_remove: [{ ids: Id[] }, void];
  /** Takes over an edit, or the song as it was. It is listened to again after that. */
  dj_edit_song: [{ id: Id; edit: ClipEdit | null }, DjSong];
  /** Plays it as the sound "dj-edit", in the headphones. */
  dj_try_edit: [{ id: Id; edit: ClipEdit }, void];
  /** Plays it from its best part on as the sound "dj-song", in the headphones. */
  dj_listen: [{ id: Id }, void];
  /** Peaks of the untouched song, 0 to 1. */
  dj_song_wave: [{ id: Id; count: number }, { duration: number; bars: number[] }];
  /** Twice the tempo, or half of it, when it was heard wrong. */
  dj_song_pace: [{ id: Id; twice: boolean }, DjSong];
  /** The song as a sound that can be tried, added or edited. */
  dj_draft_song: [{ id: Id }, Draft];
  /** The sound that the editor opens for it. Saving that one changes the song too. */
  dj_to_studio: [{ id: Id }, Sound];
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
  /** A ready-made look on the whole deck, or none. Heard at once. */
  dj_look: [{ deck: Side; look: string | null }, void];
  /** Effects of one's own on the whole deck, live. */
  dj_effects: [{ deck: Side; effects: EffectConfig[] }, void];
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
  djMashup: MashupState;
  /** How far a song has been split, or null when that is over. */
  djSplit: { id: Id; progress: number | null };
  /** How much of what splits songs was downloaded, 0 to 1. */
  djStems: number;
}
