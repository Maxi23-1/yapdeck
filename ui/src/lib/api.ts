// The whole contract between the window and the Rust side. Every command and event is listed here.

import type { DjCommands, DjEvents, DropKind, MashupNames } from "../dj/api";

export type Id = string;

export type PlayMode = "restart" | "toggle" | "overlap" | "hold" | "loop";
export type SourceId =
  | "youtube"
  | "soundcloud"
  | "myinstants"
  | "tiktok"
  | "voicemod"
  | "youtubemusic"
  | "spotify"
  | "tidal"
  | "deezer"
  | "link";

export interface EffectConfig {
  kind: string;
  enabled: boolean;
  params: Record<string, number>;
}

export interface ClipEdit {
  start: number;
  end: number | null;
  fade_in: number;
  fade_out: number;
  speed: number;
  pitch: number;
  reverse: boolean;
  effects: EffectConfig[];
}

export interface Sound {
  id: Id;
  title: string;
  /** Seconds, after edits. */
  duration: number;
  /** 0 to 255, at most 96 bars. */
  bars: number[];
  /** Palette index 0 to 11, or null to follow the first collection. */
  color: number | null;
  emoji: string | null;
  collections: Id[];
  favorite: boolean;
  /** 0 to 2, on top of loudness matching. */
  volume: number;
  mode: PlayMode | null;
  /** Stop everything else when this plays. */
  solo: boolean;
  /** null: both. */
  target: "me" | "others" | null;
  hotkey: string | null;
  edit: ClipEdit | null;
  source: { id: SourceId; url: string; author: string | null; license: string | null } | null;
  /** The project it was last saved from in the sound editor. */
  project: Id | null;
  /** Extension of the file from before the sound editor changed it, which can be brought back. */
  before: string | null;
  /** Milliseconds since 1970. */
  added: number;
  plays: number;
  lastPlayed: number | null;
}

export interface Collection {
  id: Id;
  name: string;
  color: number;
  emoji: string | null;
  /** Plays a random sound from the collection, never the same twice in a row. */
  hotkey: string | null;
}

/** Sounds in an order of their own. The same one may be in it several times. */
export interface Playlist {
  id: Id;
  name: string;
  color: number;
  emoji: string | null;
  /** May still name sounds that were deleted, in case they come back. */
  sounds: Id[];
}

/** One turn of a sound in the queue, which may have several. */
export interface QueueEntry {
  id: number;
  sound: Id;
  /** It could not be played, and is passed over. */
  failed: boolean;
}

export interface QueueState {
  /** What has played, what plays and what comes, in that order. */
  entries: QueueEntry[];
  /** The entry whose turn it is. As many as there are entries when everything has played. */
  at: number;
  /** waiting: between two sounds. When stopped, the entry at `at` comes next. */
  status: "stopped" | "playing" | "paused" | "waiting";
  /** Id of its own sound in the list of what plays. */
  playing: number | null;
  shuffle: boolean;
  repeat: "off" | "all" | "one";
  /** Seconds from one sound to the next, -12 to 12. Below zero they overlap. */
  between: number;
}

export interface Look {
  body: string;
  eyes: string;
  mouth: string;
  top: string;
}

export interface Voice {
  id: Id;
  name: string;
  category: string;
  about: string;
  color: string;
  look: Look;
  chain: EffectConfig[];
  /** Made or changed by the user. A changed preset keeps its id and can be reset. */
  custom: boolean;
  changed: boolean;
  favorite: boolean;
  hotkey: string | null;
}

export interface ParamSpec {
  id: string;
  name: string;
  min: number;
  max: number;
  default: number;
  step: number;
  unit: string;
  scale: "linear" | "log";
  choices: string[];
}

export interface EffectSpec {
  kind: string;
  name: string;
  about: string;
  group: string;
  params: ParamSpec[];
}

export interface ClipPreset {
  id: string;
  name: string;
  about: string;
  edit: ClipEdit;
}

export interface Device {
  id: string;
  name: string;
  isDefault: boolean;
  isVirtual: boolean;
}

export type Theme = "dark" | "light" | "system";

export interface Settings {
  onboarded: boolean;
  language: string | null;
  // Audio
  input: string | null;
  output: string | null;
  /** direct: into the real microphone (Windows). virtual: through a cable. off: only your headphones. */
  route: "direct" | "virtual" | "off";
  virtualOutput: string | null;
  /** How loud sounds are for you, 0 to 5. 1 is the normal level. */
  monitorVolume: number;
  /** How loud sounds are for others, 0 to 5. */
  micVolume: number;
  /** How loud your voice is for others, 0 to 4. */
  voiceVolume: number;
  matchLoudness: boolean;
  /** LUFS */
  targetLoudness: number;
  muteVoiceWhilePlaying: boolean;
  /** dB, 0 is off, up to 30 */
  duckSounds: number;
  /** Takes background noise out of your voice. */
  noiseFilter: "off" | "light" | "balanced" | "strong";
  /** How much of the noise goes, 0 to 1. */
  noiseStrength: number;
  /** Complete silence while nobody talks. */
  noiseSilence: boolean;
  /** ms */
  stopFade: number;
  // Playing
  defaultMode: PlayMode;
  soloByDefault: boolean;
  // Push to talk
  autoTalk: boolean;
  talkKey: string | null;
  // Global hotkeys
  hotkeysEnabled: boolean;
  stopKey: string | null;
  voiceKey: string | null;
  hearSelfKey: string | null;
  randomKey: string | null;
  nextVoiceKey: string | null;
  previousVoiceKey: string | null;
  muteSoundsKey: string | null;
  muteMicKey: string | null;
  showKey: string | null;
  /** Pages whose explanation was shown already. */
  seen: string[];
  queueNextKey: string | null;
  queuePreviousKey: string | null;
  queuePauseKey: string | null;
  // Look
  theme: Theme;
  accent: number;
  padSize: "small" | "medium" | "large";
  padStyle: "tile" | "wave" | "list";
  showHotkeys: boolean;
  reduceMotion: boolean;
  // App
  autostart: boolean;
  startHidden: boolean;
  closeToTray: boolean;
  /** Free the window's memory while minimised, not only when closed to the tray. */
  sleepWhenMinimized: boolean;
  checkUpdates: boolean;
  // Phone remote
  remote: boolean;
  remotePort: number;
  // Per-game profiles
  profiles: Profile[];
}

export interface Profile {
  id: Id;
  name: string;
  /** Executable name, e.g. "game.exe". */
  program: string;
  /** null leaves the current voice, "" switches effects off. */
  voice: Id | null;
  hotkeys: boolean;
  talkKey: string | null;
}

export interface MicStatus {
  /** This system can use the real microphone. */
  supported: boolean;
  /** The component is installed on the chosen microphone. */
  attached: boolean;
  /** Installed, but from another version. */
  outdated: boolean;
  /** Sits where no program can skip it, not even one that wants the microphone without processing. */
  everywhere: boolean;
  /** A program is recording right now, so sounds and effects are reaching it. */
  live: boolean;
}

/**
 * What other programs get from the chosen microphone. works: sounds and effects. partly: the same,
 * except for programs that want the microphone without processing. ignored: only the plain
 * microphone. closed: nothing, it is unplugged, switched off or not allowed.
 */
export type MicCheck = "works" | "partly" | "ignored" | "closed";

/** A program that records while nothing of ours gets to it. */
export interface Bypass {
  program: string;
  /** For which there are instructions. */
  discord: boolean;
  /** The microphone it uses, if it is not the chosen one. */
  microphone: { id: string; name: string } | null;
}

/** Every running copy of one program that can make sound. */
export interface MixerProgram {
  id: string;
  name: string;
  /** How loud it is for you, 0 to 5. Above 1 Yapdeck plays it instead of the program itself. */
  volume: number;
  muted: boolean;
  /** Peak right now, 0 to 1. */
  level: number;
  /** Has a sound stream open, even if it is silent. */
  active: boolean;
  /** Id of the output device chosen for it, or null for the system's default. */
  output: string | null;
  /** How loud others hear it, 0 to 5, or null if they do not. */
  shared: number | null;
  /** What it goes through, or null. */
  effect: ProgramEffect | null;
}

/** The effects of a program, off again once Yapdeck closes. */
export interface ProgramEffect {
  /** Where it began, for the face on the button. */
  voice: Id | null;
  chain: EffectConfig[];
  quick: Quick;
}

export interface MixerView {
  /** Whether this system lets one program change the volume of others. Only Windows does. */
  supported: boolean;
  /** The system's own volume. */
  master: { volume: number; muted: boolean; level: number } | null;
  /** Sorted. The one with id "system" is the system's own beeps. */
  programs: MixerProgram[];
}

/** What is out of the ordinary in the mixer, shown wherever the user is. */
export interface MixerState {
  micMuted: boolean;
  /** Your sounds are muted, for you and for others. */
  soundsMuted: boolean;
  /** Names of the programs that others hear. */
  sharing: string[];
}

export interface VoiceState {
  on: boolean;
  current: Id | null;
  hearSelf: boolean;
}

/** The controls above the voices. They change your voice whatever voice is on. */
export interface Quick {
  /** Semitones, -12 to 12. */
  pitch: number;
  /** 0.5 to 2. */
  speed: number;
  /** -100, tiny, to 100, giant. */
  size: number;
  /** 0 to 100. */
  echo: number;
  reverse: boolean;
  invert: boolean;
  stutter: boolean;
  dizzy: boolean;
}

export interface Playing {
  id: number;
  sound: string;
  position: number;
  duration: number;
  paused: boolean;
  looping: boolean;
}

export interface Levels {
  mic: number;
  voice: number;
  sounds: number;
  monitor: number;
  effectDelay: number;
  capturing: boolean;
}

export interface Boot {
  version: string;
  platform: "windows" | "macos" | "linux";
  sounds: Sound[];
  collections: Collection[];
  playlists: Playlist[];
  queue: QueueState;
  voices: Voice[];
  effects: EffectSpec[];
  clipPresets: ClipPreset[];
  settings: Settings;
  devices: { inputs: Device[]; outputs: Device[] };
  mic: MicStatus;
  voice: VoiceState;
  quick: Quick;
  mixer: MixerState;
  update: Update | null;
  /** Kept in one folder and updated by hand. */
  portable: boolean;
  /** Somebody measures how long the start takes. */
  timing: boolean;
}

/** A newer version that can be installed. */
export interface Update {
  version: string;
  notes: string;
}

export interface SourceInfo {
  id: SourceId;
  name: string;
  hasTrending: boolean;
}

export interface SoundHit {
  source: SourceId;
  id: string;
  title: string;
  author: string | null;
  duration: number | null;
  pageUrl: string;
  audioUrl: string | null;
  thumbnail: string | null;
  license: string | null;
}

export interface SearchPage {
  hits: SoundHit[];
  next: number | null;
}

export interface ImportTrack {
  title: string;
  artist: string | null;
  duration: number | null;
  thumbnail: string | null;
  hit: SoundHit | null;
}

export interface LinkImport {
  service: string;
  kind: "single" | "playlist";
  title: string;
  thumbnail: string | null;
  tracks: ImportTrack[];
  truncated: boolean;
}

/** A sound that is not in the library yet: downloaded or picked, waiting to be tried or edited. */
export interface Draft {
  id: Id;
  title: string;
  duration: number;
  bars: number[];
  source: Sound["source"];
}

export interface AddOptions {
  title?: string;
  collections?: Id[];
  emoji?: string | null;
  color?: number | null;
  hotkey?: string | null;
  volume?: number;
  mode?: PlayMode | null;
  edit?: ClipEdit | null;
}

export interface LocalFile {
  path: string;
  title: string;
  category: string | null;
  hotkey: string | null;
  volume: number | null;
}

export interface DetectedApp {
  app: string;
  path: string;
  count: number;
}

export interface ToolsStatus {
  ytdlp: string | null;
  jsRuntime: string | null;
  ready: boolean;
}

export interface RemoteInfo {
  running: boolean;
  /** Address with its access key, one per network interface. */
  urls: string[];
  /** SVG of a QR code for the first address. */
  qr: string | null;
  clients: number;
}

export interface AppError {
  /** offline, timeout, blocked, notFound, needsTools, unsupported, changed, io, declined, incompatible, noMic, micSilent, other */
  kind: string;
  detail?: string;
}

/** One job in a bulk import. */
export type ImportItem =
  | { type: "hit"; hit: SoundHit; options: AddOptions }
  | { type: "match"; track: ImportTrack; options: AddOptions }
  | { type: "file"; path: string; options: AddOptions };

/** What is inside a .yappack file. */
export interface Pack {
  name: string;
  color: number;
  emoji: string | null;
  /** Bytes */
  size: number;
  sounds: { title: string; emoji: string | null; duration: number }[];
}

export interface ImportProgress {
  job: Id;
  done: number;
  total: number;
  failed: { title: string; error: AppError }[];
  /** Title being worked on. */
  current: string | null;
  finished: boolean;
}

// The sound editor. Times are in seconds.

export interface Project {
  id: Id;
  name: string;
  /** The library sound that is being edited, if it is one. */
  sound: Id | null;
  tracks: Track[];
  media: Media[];
  volume: number;
  effects: EffectConfig[];
  /** null until somebody chooses one. */
  tempo: Tempo | null;
}

/** The pulse that a project is made to. */
export interface Tempo {
  bpm: number;
  /** Where the first bar begins. */
  start: number;
}

/** The pulse of a recording, at its own speed. */
export interface Beats {
  bpm: number;
  /** Moment of every beat. */
  beats: number[];
  /** The first beat that begins a bar. */
  downbeat: number;
  /** Counted in semitones from C. */
  key: { tonic: number; minor: boolean } | null;
  /** 0 to 1 */
  confidence: number;
}

export interface Track {
  id: Id;
  name: string;
  /** Palette index */
  color: number;
  volume: number;
  /** -1 is left, 1 is right. */
  pan: number;
  muted: boolean;
  solo: boolean;
  effects: EffectConfig[];
  clips: Clip[];
}

export type Line = [number, number][];

/** A stretch of a recording, placed on a track. */
export interface Clip {
  id: Id;
  name: string;
  media: Id;
  start: number;
  /** As heard, so after the change of speed. */
  length: number;
  /** Where the stretch begins in the recording, at the recording's own speed. */
  from: number;
  speed: number;
  /** Semitones */
  pitch: number;
  reverse: boolean;
  gain: number;
  fadeIn: number;
  fadeOut: number;
  /** The volume line: moments after the start of the clip, and the level at each. */
  points: Line;
  /** The filter line. Above 0 the low sounds go, below 0 the high ones. */
  sweep: Line;
  /** The bass line: how much of the low sounds is left. */
  bass: Line;
  effects: EffectConfig[];
}

/** A recording that clips are cut from. */
export interface Media {
  id: Id;
  name: string;
  ext: string;
  duration: number;
  /** Set if it is only the voice (0), the drums, the bass or the rest (3) of another recording. */
  part?: { song: Id; part: number };
}

export interface ProjectInfo {
  id: Id;
  name: string;
  sound: Id | null;
  duration: number;
  /** Milliseconds since 1970. */
  changed: number;
}

// What the sound editor has of a DJ, see `crates/studio/src/dj`.

export const MIXES = ["smooth", "bass", "filter", "singer", "echo", "wash", "riser", "epic", "tape", "cut"] as const;
export type MixStyle = (typeof MIXES)[number];
export type DjNote = "noBeat" | "farTempo" | "shorter" | "skipped";

/** What the user wants between two songs. Whatever is null is chosen. */
export interface Join {
  style: MixStyle | null;
  beats: number | null;
  /** The new song comes in with its best part instead of its beginning. */
  best: boolean | null;
  /** The new song goes back to its own tempo afterwards. */
  back: boolean | null;
}

/** What was done between two songs. */
export interface Joined {
  /** The last piece of the first song, and that of the second. */
  clips: [Id, Id];
  style: MixStyle;
  beats: number;
  best: boolean;
  back: boolean;
  from: number;
  to: number;
  /** How much faster the new song had to go, 1 for not at all. */
  tempo: number;
  /** How much louder it was made, in dB. */
  level: number;
  notes: DjNote[];
}

export interface DropWish {
  /** The closest bar line is taken. */
  at: number;
  kind: DropKind;
  beats: number;
  /** Clips it is meant for. Every song that plays there if it is empty. */
  clips: Id[];
  /** Goes on with the best part of the song. */
  jump: boolean;
}

export interface Dropped {
  project: Project;
  /** Where the tension begins, where it lands, and where everything is back to normal. */
  from: number;
  at: number;
  until: number;
  beats: number;
  jumped: boolean;
  notes: DjNote[];
}

/** A good place for a drop. */
export interface Moment {
  at: number;
  clip: Id;
  score: number;
}

export type AddMedia = { type: "file"; path: string } | { type: "sound"; id: Id } | { type: "draft"; id: Id };

/** Works on a stretch of a recording and leaves the result in a new one. */
export type Tool =
  | { type: "voice"; filter: "light" | "balanced" | "strong"; strength: number }
  /** `sample` is where only the noise is heard. */
  | { type: "noise"; strength: number; sample: [number, number] | null }
  /** Takes a minute, and needs what splits songs. */
  | { type: "karaoke" };

/** Command name: [arguments, result]. Argument names are exactly the ones Tauri receives. */
export interface Commands extends DjCommands {
  boot: [{}, Boot];
  /** For measuring the start. `at` is in milliseconds since 1970. */
  mark_time: [{ step: string; at: number }, void];
  /** Polled a few times a second while something is audible. */
  tick: [{}, { levels: Levels; playing: Playing[]; live: boolean }];

  // Playing
  play: [{ sound: Id }, void];
  release: [{ sound: Id }, void];
  play_random: [{ collection: Id | null }, void];
  stop: [{ id: number }, void];
  stop_all: [{}, void];
  pause: [{ id: number; paused: boolean }, void];
  seek: [{ id: number; seconds: number }, void];
  set_loop: [{ id: number; looping: boolean }, void];

  // The queue. Every change comes back as a "queue" event.
  /** At the end, or in front of what comes. Returns the new entries. Nothing starts because of it. */
  queue_add: [{ sounds: Id[]; next: boolean }, number[]];
  /** Goes on, or jumps to an entry. */
  queue_play: [{ entry: number | null }, void];
  /** Plays these instead. Shuffle stays as it is if it is null. */
  queue_replace: [{ sounds: Id[]; first: number | null; shuffle: boolean | null }, void];
  queue_pause: [{ paused: boolean }, void];
  queue_next: [{}, void];
  /** Starts the sound over, or goes back during its first seconds. */
  queue_previous: [{}, void];
  /** Moves entries that have yet to play in front of another one, or to the end. */
  queue_move: [{ entries: number[]; before: number | null }, void];
  queue_remove: [{ entries: number[] }, void];
  /** Leaves only what plays. */
  queue_clear: [{}, void];
  /** Takes back the last removal, clearing or replacement. */
  queue_undo: [{}, void];
  queue_options: [{ options: Partial<Pick<QueueState, "shuffle" | "repeat" | "between">> }, void];

  // Playlists. Every change comes back as a "playlists" event.
  create_playlist: [{ name: string; color: number; emoji: string | null; sounds: Id[] }, Playlist];
  update_playlist: [{ id: Id; patch: Partial<Playlist> }, void];
  delete_playlist: [{ id: Id }, void];
  restore_playlist: [{ playlist: Playlist; at: number }, void];
  reorder_playlists: [{ ids: Id[] }, void];
  /** From the sound at place `first`, or from the start. */
  play_playlist: [{ id: Id; first: number | null; shuffle: boolean | null }, void];

  // Library
  update_sound: [{ id: Id; patch: Partial<Sound> }, Sound];
  update_sounds: [{ ids: Id[]; patch: Partial<Sound> }, void];
  /** Adds or removes sounds from one collection. */
  assign: [{ ids: Id[]; collection: Id; on: boolean }, void];
  /** Puts a copy next to each one, with its own files and without its hotkey. */
  duplicate_sounds: [{ ids: Id[] }, Sound[]];
  /** Moves to a bin that is emptied on exit, so it can be undone. */
  delete_sounds: [{ ids: Id[] }, void];
  restore_sounds: [{ ids: Id[] }, void];
  reorder_sounds: [{ ids: Id[]; before: Id | null }, void];
  create_collection: [{ name: string; color: number; emoji: string | null }, Collection];
  update_collection: [{ id: Id; patch: Partial<Collection> }, void];
  delete_collection: [{ id: Id }, void];
  reorder_collections: [{ ids: Id[] }, void];
  /** Peaks for the editor, 0 to 1. Works for sounds and drafts, always of the unedited audio. */
  waveform: [{ id: Id; count: number }, { duration: number; bars: number[] }];
  /** Renders the edit to a temporary file and plays it in the headphones, or to others too. */
  preview_edit: [{ id: Id; edit: ClipEdit; toOthers: boolean }, void];
  apply_edit: [{ id: Id; edit: ClipEdit | null }, Sound];
  export_sounds: [{ ids: Id[]; path: string }, void];
  reveal_sound: [{ id: Id }, void];
  /** Files with the sounds' own names, for other programs. */
  share_files: [{ ids: Id[] }, string[]];
  /** Carries files from `share_files` or `studio_share` out of the window. True if a program took them. */
  drag_files: [{ files: string[] }, boolean];
  /** Puts the sounds on the system's clipboard as files. */
  copy_sounds: [{ ids: Id[] }, void];
  /** Takes back what the sound editor did. */
  restore_original: [{ id: Id }, Sound];
  /** Writes a .yappack file with a whole collection, or with `ids` if it is null. */
  share_sounds: [{ ids: Id[]; collection: Id | null; path: string }, void];
  read_pack: [{ path: string }, Pack];
  /** Adds what is not there yet to the collection of the same name. Progress arrives as "import" events. */
  add_pack: [{ path: string }, { collection: Id; adding: number; job: Id | null }];

  // The sound editor
  /** The open project, or the last one. */
  studio_current: [{}, Project | null];
  studio_new: [{ sound: Id | null }, Project];
  studio_open: [{ id: Id }, Project];
  /** Takes over what was changed. Heard at once, and saved soon after. */
  studio_set: [{ project: Project }, void];
  studio_projects: [{}, ProjectInfo[]];
  studio_delete: [{ id: Id }, void];
  /** Decoding goes on in the background, see the "media" event. Until then the duration may be a little off. */
  studio_add: [{ from: AddMedia }, Media];
  /** Three bytes for every 256 samples: lowest, highest (both signed) and average level. Of what is decoded already. */
  studio_overview: [{ media: Id }, ArrayBuffer];
  /** `count` pairs of 16-bit numbers: lowest and highest. */
  studio_detail: [{ media: Id; from: number; to: number; count: number }, ArrayBuffer];
  /** Plays as the sound "studio". Ends at `to`, or starts over at `from`. */
  studio_play: [{ at: number; from: number | null; to: number | null; looped: boolean; toOthers: boolean }, void];
  studio_tool: [{ media: Id; from: number; to: number; tool: Tool }, Media];
  studio_make: [{ what: "beep" | "noise"; seconds: number; hertz: number }, Media];
  studio_silences: [{ media: Id; from: number; to: number; below: number; shortest: number }, [number, number][]];
  studio_loudness: [{ media: Id; from: number; to: number }, { loudness: number; peak: number }];
  /** Finds the pulse and the key of a recording. Takes a moment. */
  studio_beats: [{ media: Id }, Beats];
  /** The extension decides the format: mp3 or wav. */
  studio_export: [{ from: number | null; to: number | null; path: string }, void];
  /** Into a sound of the library, or as a new one. */
  studio_save: [{ sound: Id | null; options: AddOptions }, Sound];
  /** Renders some clips to a file for `drag_files`. */
  studio_share: [{ clips: Project }, string];
  /** The same, onto the clipboard. */
  studio_copy: [{ clips: Project }, void];
  /** Mixes the songs of `row`, each of them any clip of it, into each other. What comes back is not open yet. */
  studio_mix: [{ project: Project; row: Id[]; joins: Join[]; names: Record<string, string> }, { project: Project; joins: Joined[] }];
  studio_drop: [{ project: Project; wish: DropWish; names: Record<string, string> }, Dropped];
  /** Listens to every song in the project first, which takes a moment. */
  studio_moments: [{}, Moment[]];
  /** What recordings of the project are called where the DJ page works on them. */
  studio_guests: [{ media: Media[] }, Id[]];
  /** Takes a minute. Without parts in which there is nothing. Null if it was cancelled. */
  studio_split: [{ media: Media }, { media: Media; gain: number }[] | null];
  /** The last mashup, as tracks for this project or as a project of its own that is open then. */
  studio_take_mashup: [{ names: MashupNames; fresh: boolean }, Project];
  /** Files on the clipboard. `own` if `studio_copy` put them there. */
  studio_clipboard: [{}, { own: boolean; files: string[] }];

  // Finding and adding
  sources: [{}, SourceInfo[]];
  search: [{ source: SourceId; query: string; page: number }, SearchPage];
  trending: [{ source: SourceId; page: number }, SearchPage];
  /** Downloads to a temporary place. Used by "try once" and before editing. */
  draft_from_hit: [{ hit: SoundHit }, Draft];
  draft_from_file: [{ path: string }, Draft];
  play_draft: [{ id: Id; toOthers: boolean }, void];
  drop_draft: [{ id: Id }, void];
  add_draft: [{ id: Id; options: AddOptions }, Sound];
  resolve_link: [{ url: string }, LinkImport];
  scan_paths: [{ paths: string[] }, LocalFile[]];
  detect_apps: [{}, DetectedApp[]];
  read_list: [{ path: string }, LocalFile[]];
  /** Returns at once; progress arrives as "import" events. */
  start_import: [{ items: ImportItem[] }, Id];
  cancel_import: [{ job: Id }, void];
  add_starter_sounds: [{}, void];
  tools_status: [{}, ToolsStatus];
  /** Progress arrives as "tools" events, 0 to 1. */
  install_tools: [{}, ToolsStatus];
  /** The strong noise filter is a download of its own. */
  has_strong_filter: [{}, boolean];
  /** Progress arrives as "filter" events, 0 to 1. */
  install_strong_filter: [{}, void];
  start_recording: [{}, void];
  stop_recording: [{}, Draft];

  // Voice
  set_voice: [{ id: Id | null }, void];
  set_voice_on: [{ on: boolean }, void];
  set_hear_self: [{ on: boolean }, void];
  /** Changes what is heard right away, without saving. */
  set_param: [{ effect: number; param: string; value: number }, void];
  set_effect_enabled: [{ effect: number; on: boolean }, void];
  set_chain: [{ chain: EffectConfig[] }, void];
  /** Heard right away, and remembered. */
  set_quick: [{ quick: Quick }, void];
  /** Saves this voice together with the quick controls as a new one, which is then in use. The controls go back to nothing. */
  keep_quick: [{ voice: Voice }, Voice];
  /** Creates (empty id) or overwrites a voice. */
  save_voice: [{ voice: Voice }, Voice];
  reset_voice: [{ id: Id }, Voice];
  delete_voice: [{ id: Id }, void];
  update_voice: [{ id: Id; patch: { favorite?: boolean; hotkey?: string | null } }, void];
  export_voice: [{ id: Id; path: string }, void];
  import_voice: [{ path: string }, Voice];

  // Settings and devices
  /** Files that were double-clicked since the last call. An "opened" event says when to ask. */
  take_opened: [{}, string[]];
  update_settings: [{ patch: Partial<Settings> }, Settings];
  devices: [{}, Boot["devices"]];
  watch_mic: [{ on: boolean }, void];
  mic_status: [{}, MicStatus];
  /**
   * Shows the Windows permission prompt. Fails with kind "declined" if refused, and "incompatible"
   * if the microphone does not take the component in any way. Can take 20 seconds.
   */
  attach_mic: [{}, MicStatus];
  detach_mic: [{}, MicStatus];
  /** Records for up to a few seconds to see what other programs get. */
  check_mic: [{}, MicCheck];
  /** Takes a moment if there is one. */
  find_bypass: [{}, Bypass | null];
  /** Opens the voice settings of Discord. */
  open_discord: [{}, void];

  // Mixer
  /** Polled many times a second while the mixer is on screen. */
  mixer: [{}, MixerView];
  mute_mic: [{ on: boolean }, void];
  mute_sounds: [{ on: boolean }, void];
  set_program_volume: [{ id: string; volume: number }, void];
  set_program_muted: [{ id: string; muted: boolean }, void];
  /** Puts a program through effects, for you and for others. May be sent often while a slider moves. */
  set_program_effect: [{ id: string; effect: ProgramEffect | null }, void];
  set_program_output: [{ id: string; output: string | null }, void];
  /** Lets others hear a program at this level, 0 to 5, or stops it with null. */
  share_program: [{ id: string; name: string; level: number | null }, void];
  set_master: [{ volume: number | null; muted: boolean | null }, void];
  /** A PNG file. Empty if there is no icon. */
  program_icon: [{ id: string }, ArrayBuffer];
  /** Turns global hotkeys off while a new one is being recorded in the window. */
  suspend_hotkeys: [{ on: boolean }, void];
  running_programs: [{}, { program: string; title: string }[]];
  remote_info: [{}, RemoteInfo];
  /** Invalidates every phone and Stream Deck that was paired. */
  reset_remote_key: [{}, RemoteInfo];
  storage: [{}, { sounds: number; cache: number; path: string }];
  clear_cache: [{}, void];
  open_folder: [{}, void];
  export_backup: [{ path: string }, void];
  import_backup: [{ path: string }, void];
  check_update: [{}, Update | null];
  /** Opens the download page instead in a portable version. */
  install_update: [{}, void];
  open_url: [{ url: string }, void];
}

/** Event name: payload. */
export interface Events extends DjEvents {
  /** Sounds or collections were added, removed, moved or changed. */
  library: { sounds: Sound[]; collections: Collection[] };
  /** One sound changed or is new. Cheaper than a whole library. */
  sound: Sound;
  voices: Voice[];
  voice: VoiceState;
  quick: Quick;
  settings: Settings;
  playing: Playing[];
  playlists: Playlist[];
  queue: QueueState;
  devices: Boot["devices"];
  mic: MicStatus;
  mixer: MixerState;
  import: ImportProgress;
  /** A recording of the open project is being decoded, or one at another speed is ready. `duration` is what there is so far. */
  media: { name: string; state: "growing" | "ready" | "failed"; duration: number };
  opened: null;
  /** The browser engine has grown a lot and nobody is there. */
  heavy: null;
  tools: number;
  filter: number;
  /** A sound could not be played, a hotkey could not be registered, and so on. */
  problem: { kind: string; detail: string };
  update: Update | null;
  /** Progress of an update that is being installed, 0 to 1. */
  updating: number;
}
