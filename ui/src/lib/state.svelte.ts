import type {
  AppError,
  Boot,
  Bypass,
  Collection,
  EffectSpec,
  Id,
  ImportProgress,
  Levels,
  Playing,
  Playlist,
  Quick,
  QueueState,
  Settings,
  Sound,
  Voice,
} from "./api";
import { call, listen, type FileDrop } from "./bridge";
import { hurryLanguage, setLanguage, t, type Key } from "./i18n.svelte";
import { PALETTE, hashColor, paint } from "./palette";
import { isNeutral, NEUTRAL } from "./quick";

export type Page = "sounds" | "editor" | "voices" | "mixer" | "discover" | "dj" | "settings";

/** What playback calls the project in the sound editor. */
export const STUDIO = "studio";

const SILENT: Levels = {
  mic: 0,
  voice: 0,
  sounds: 0,
  monitor: 0,
  effectDelay: 0,
  capturing: false,
};

/** Lists come and go whole, so they are kept out of deep reactivity. */
class App {
  version = $state("");
  platform = $state<Boot["platform"]>("windows");
  portable = $state(false);
  timing = false;
  /** False for a moment after the start, while the system is still being asked for its devices. */
  looked = $state(true);
  sounds = $state.raw<Sound[]>([]);
  collections = $state.raw<Collection[]>([]);
  voices = $state.raw<Voice[]>([]);
  effects = $state.raw<EffectSpec[]>([]);
  clipPresets = $state.raw<Boot["clipPresets"]>([]);
  settings = $state.raw<Settings>({} as Settings);
  devices = $state.raw<Boot["devices"]>({ inputs: [], outputs: [] });
  mic = $state.raw<Boot["mic"]>({ supported: false, attached: false, outdated: false, everywhere: false, live: false });
  /** Who records without getting anything from us, while nobody else does. */
  bypass = $state.raw<Bypass | null>(null);
  /** How much of the strong noise filter was downloaded, while it is. */
  filterProgress = $state<number | null>(null);
  voice = $state.raw<Boot["voice"]>({ on: false, current: null, hearSelf: false });
  quick = $state.raw<Quick>(NEUTRAL);

  mixer = $state.raw<Boot["mixer"]>({ micMuted: false, soundsMuted: false, sharing: [] });

  playlists = $state.raw<Playlist[]>([]);
  queue = $state.raw<QueueState>({ entries: [], at: 0, status: "stopped", playing: null, shuffle: false, repeat: "off", between: 0 });

  playing = $state.raw<Playing[]>([]);
  levels = $state.raw<Levels>(SILENT);

  page = $state<Page>("sounds");
  /** Looking for sounds online during the welcome tour, which covers the pages. */
  exploring = $state(false);
  /** The collection or playlist on screen, or one of "all", "favorites" and "unsorted". */
  shelf = $state<string>("all");
  settingsSection = $state<string>("audio");
  /** The dialog on top, if any. */
  sheet = $state<Sheet | null>(null);
  /** The sound that the sound editor is to open next. */
  editing = $state<Id | null>(null);
  /** A page that takes dropped files itself. */
  dropper: ((event: FileDrop) => void) | null = null;
  imports = $state.raw<ImportProgress | null>(null);
  update = $state.raw<import("./api").Update | null>(null);

  /** The quick controls are changing your voice right now. */
  quickOn = $derived(!isNeutral(this.quick));
  /** Something changes your voice, so what others hear is not what the microphone gives. */
  voiceChanged = $derived(this.voice.on || this.quickOn);

  currentVoice = $derived(this.voices.find((voice) => voice.id === this.voice.current) ?? null);
  byId = $derived(new Map(this.sounds.map((sound) => [sound.id, sound])));
  collectionById = $derived(new Map(this.collections.map((c) => [c.id, c])));
  effectByKind = $derived(new Map(this.effects.map((effect) => [effect.kind, effect])));
  /** Playback by sound id. The newest wins when a sound overlaps itself. */
  playingBySound = $derived(new Map(this.playing.map((item) => [item.sound, item])));
}

export type Sheet =
  | { type: "edit"; sound: Id }
  | { type: "draft"; draft: import("./api").Draft }
  | { type: "import"; source: import("./api").LinkImport }
  | { type: "files"; files: import("./api").LocalFile[]; title: string }
  | { type: "collection"; collection: Collection | null; adding?: Id[] }
  | { type: "playlist"; playlist: Playlist | null; adding?: Id[] }
  | { type: "add" }
  | { type: "pack"; path: string; pack: import("./api").Pack }
  | { type: "hotkey"; sound: Id }
  | { type: "tools"; retry: () => void }
  | { type: "update" }
  | { type: "heard" }
  | { type: "lab" };

export const app = new App();

export interface Toast {
  id: number;
  text: string;
  tone: "plain" | "bad";
  action?: { label: string; run: () => void };
}

let nextToast = 1;
export const toasts = $state<Toast[]>([]);

export function toast(text: string, options: Partial<Pick<Toast, "tone" | "action">> = {}) {
  const id = nextToast++;
  toasts.push({ id, text, tone: "plain", ...options });
  if (toasts.length > 3) toasts.shift();
  setTimeout(() => dismiss(id), options.action ? 7000 : 4500);
}

export function dismiss(id: number) {
  const at = toasts.findIndex((item) => item.id === id);
  if (at >= 0) toasts.splice(at, 1);
}

const ERRORS: Record<string, Key> = {
  offline: "error.offline",
  timeout: "error.timeout",
  blocked: "error.blocked",
  notFound: "error.notFound",
  needsTools: "error.needsTools",
  unsupported: "error.unsupported",
  changed: "error.changed",
  io: "error.io",
  incompatible: "error.incompatible",
  noMic: "error.noMic",
  micSilent: "error.micSilent",
  noBeat: "error.noBeat",
  nothingFits: "error.nothingFits",
  lowMemory: "error.lowMemory",
  stems: "error.stems",
  tooShort: "error.tooShort",
  needsParts: "error.needsParts",
};

export function describe(error: unknown): string {
  const { kind } = (error ?? {}) as AppError;
  return t(ERRORS[kind] ?? "error.other");
}

/** Runs a command and turns a failure into a message. Resolves to undefined if it failed. */
let working = 0;

/** Whether something was asked for and is not done yet. */
export const isWorking = () => working > 0;

export async function attempt<T>(work: Promise<T>): Promise<T | undefined> {
  working++;
  try {
    return await work;
  } catch (error) {
    if ((error as AppError)?.kind !== "declined") toast(describe(error), { tone: "bad" });
    return undefined;
  } finally {
    working--;
  }
}

export async function start() {
  hurryLanguage();
  const boot = await call("boot");
  Object.assign(app, {
    version: boot.version,
    platform: boot.platform,
    sounds: boot.sounds,
    collections: boot.collections,
    playlists: boot.playlists,
    queue: boot.queue,
    voices: boot.voices,
    effects: boot.effects,
    clipPresets: boot.clipPresets,
    devices: boot.devices,
    mic: boot.mic,
    voice: boot.voice,
    quick: boot.quick,
    mixer: boot.mixer,
    update: boot.update,
    portable: boot.portable,
    timing: boot.timing,
  });
  applySettings(boot.settings);
  await setLanguage(boot.settings.language);

  listen("library", ({ sounds, collections }) => {
    app.sounds = sounds;
    app.collections = collections;
  });
  listen("sound", (sound) => replaceSound(sound));
  listen("voices", (voices) => (app.voices = voices));
  listen("voice", (voice) => {
    app.voice = voice;
    wake();
  });
  listen("quick", (quick) => (app.quick = quick));
  listen("settings", applySettings);
  listen("devices", (devices) => (app.devices = devices));
  listen("mic", (mic) => {
    app.mic = mic;
    wake();
  });
  listen("mixer", (mixer) => (app.mixer = mixer));
  listen("playing", (playing) => {
    app.playing = playing;
    wake();
  });
  listen("playlists", (playlists) => (app.playlists = playlists));
  listen("queue", (queue) => (app.queue = queue));
  listen("import", (progress) => (app.imports = progress));
  listen("problem", ({ kind, detail }) => {
    const key = `problem.${kind}` as Key;
    const text = t(key, { detail });
    toast(text === key ? t("error.other") : text, { tone: "bad" });
  });
  listen("filter", (progress) => (app.filterProgress = progress));
  listen("update", (update) => (app.update = update));
  document.addEventListener("visibilitychange", wake);
  matchMedia("(prefers-color-scheme: light)").addEventListener("change", applyLook);
  wake();
  if (!boot.devices.inputs.length && !boot.devices.outputs.length) lookForDevices();
}

/** The app was faster than the system, which takes its time with devices right after the start. */
async function lookForDevices() {
  app.looked = false;
  try {
    app.devices = await call("devices");
    app.mic = await call("mic_status");
  } catch {
    // The settings ask again.
  }
  app.looked = true;
}

/** Takes the new state of a sound, or adds it if it is new. */
export function replaceSound(sound: Sound) {
  app.sounds = app.byId.has(sound.id) ? app.sounds.map((old) => (old.id === sound.id ? sound : old)) : [...app.sounds, sound];
}

// Meters and progress. Polled only while the window is visible and something moves.

/** Sounds shorter than this, in seconds, move visibly from one moment to the next. */
export const BRIEF = 12;
let polling = false;
let watchers = 0;

/** Asks for live microphone levels for as long as a view needs them. Returns the undo. */
export function watchLevels(): () => void {
  if (watchers++ === 0) call("watch_mic", { on: true }).catch(() => {});
  wake();
  return () => {
    if (--watchers === 0) call("watch_mic", { on: false }).catch(() => {});
  };
}

function isMoving(): boolean {
  return app.playing.length > 0 || watchers > 0 || app.voice.hearSelf || (app.voiceChanged && app.mic.live);
}

function wake() {
  if (polling || document.hidden || !isMoving()) return;
  polling = true;
  poll();
}

async function poll() {
  try {
    const { levels, playing, live } = await call("tick");
    const { levels: before } = app;
    const fall = (now: number, before: number) => Math.max(now, before * 0.72);
    app.levels = {
      ...levels,
      mic: fall(levels.mic, before.mic),
      voice: fall(levels.voice, before.voice),
      sounds: fall(levels.sounds, before.sounds),
      monitor: fall(levels.monitor, before.monitor),
    };
    // An empty list that replaces an empty list would still redraw every pad.
    if (playing.length || app.playing.length) app.playing = playing;
    if (live !== app.mic.live) app.mic = { ...app.mic, live };
  } catch {
    // The next tick tries again.
  }
  if (document.hidden || !isMoving()) {
    polling = false;
    app.levels = SILENT;
    return;
  }
  // Often enough for a moving mouth or a short sound, but not when there is little to show.
  const { mic, voice, sounds, monitor } = app.levels;
  const speaking = watchers > 0 || app.voice.hearSelf || (app.voiceChanged && app.mic.live);
  const quiet = Math.max(mic, voice, sounds, monitor) < 0.01 && app.playing.length === 0;
  const brief = app.playing.some((item) => item.duration < BRIEF && !item.paused);
  setTimeout(poll, quiet ? 150 : speaking || brief ? 45 : 120);
}

/** Looks who is recording while the window has nothing to show. Returns the undo. */
export function watchListeners(): () => void {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout>;
  const look = async () => {
    const wanted = !document.hidden && app.settings.route === "direct" && app.mic.attached;
    let next: Bypass | null = null;
    try {
      const live = wanted && (await call("tick")).live;
      if (wanted && !live) next = await call("find_bypass");
      if (wanted && !stopped && live !== app.mic.live) app.mic = { ...app.mic, live };
    } catch {
      // The next look tries again.
    }
    if (stopped) return;
    if (JSON.stringify(next) !== JSON.stringify(app.bypass)) app.bypass = next;
    timer = setTimeout(look, app.sheet?.type === "heard" ? 1000 : 5000);
  };
  look();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}

// Settings

export function applySettings(settings: Settings) {
  const languageChanged = settings.language !== app.settings.language;
  app.settings = settings;
  applyLook();
  if (languageChanged && app.version) setLanguage(settings.language);
}

function applyLook() {
  const { theme, accent, reduceMotion } = app.settings;
  const light =
    theme === "light" ||
    (theme === "system" && matchMedia("(prefers-color-scheme: light)").matches);
  const root = document.documentElement;
  root.dataset.theme = light ? "light" : "dark";
  root.dataset.motion = reduceMotion ? "off" : "on";
  root.style.setProperty("--accent", paint(accent));
}

let tried: Partial<Settings> = {};
let trying: ReturnType<typeof setTimeout> | undefined;

/** Makes a setting heard while its slider still moves. {@link saveSettings} has the last word. */
export function trySettings(patch: Partial<Settings>) {
  tried = { ...tried, ...patch };
  trying ??= setTimeout(() => {
    call("update_settings", { patch: tried }).catch(() => {});
    trying = undefined;
    tried = {};
  }, 50);
}

export async function saveSettings(patch: Partial<Settings>) {
  clearTimeout(trying);
  trying = undefined;
  tried = {};
  // Shown at once; the reply corrects it if the shell had other ideas.
  applySettings({ ...app.settings, ...patch });
  const saved = await attempt(call("update_settings", { patch }));
  if (saved) applySettings(saved);
}

let fetching: Promise<boolean> | null = null;

/** Downloads the strong noise filter unless it is there. False if that failed. */
export function needStrongFilter(): Promise<boolean> {
  fetching ??= fetchStrongFilter().finally(() => (fetching = null));
  return fetching;
}

async function fetchStrongFilter(): Promise<boolean> {
  if (await call("has_strong_filter").catch(() => false)) return true;
  app.filterProgress = 0;
  const done = await attempt(call("install_strong_filter").then(() => true));
  app.filterProgress = null;
  return done ?? false;
}

let chosenNoise: Settings["noiseFilter"] = "off";

export async function chooseNoise(noiseFilter: Settings["noiseFilter"]) {
  chosenNoise = noiseFilter;
  if (noiseFilter === "strong" && !(await needStrongFilter())) return;
  // Another one may have been chosen during the download.
  if (chosenNoise === noiseFilter) await saveSettings({ noiseFilter });
}

// Library helpers

/** Opens the page that looks for sounds online, wherever the user is. */
export function explore() {
  if (app.settings.onboarded) app.page = "discover";
  else app.exploring = true;
}

/** Opens a sound in the sound editor. */
export function openEditor(id: Id) {
  app.editing = id;
  app.page = "editor";
}

export function soundColor(sound: Pick<Sound, "id" | "color" | "collections">): string {
  if (sound.color !== null) return PALETTE[sound.color % PALETTE.length];
  const collection = app.collectionById.get(sound.collections[0]);
  return paint(collection ? collection.color : hashColor(sound.id));
}

export async function patchSound(id: Id, patch: Partial<Sound>) {
  const before = app.byId.get(id);
  if (before) replaceSound({ ...before, ...patch });
  const saved = await attempt(call("update_sound", { id, patch }));
  if (saved) replaceSound(saved);
  else if (before) replaceSound(before);
}

export async function deleteSounds(ids: Id[], message: string) {
  const gone = new Set(ids);
  const before = app.sounds;
  app.sounds = app.sounds.filter((sound) => !gone.has(sound.id));
  try {
    await call("delete_sounds", { ids });
  } catch (error) {
    app.sounds = before;
    toast(describe(error), { tone: "bad" });
    return;
  }
  toast(message, {
    action: {
      label: t("action.undo"),
      run: () => attempt(call("restore_sounds", { ids })),
    },
  });
}

export function effectiveMode(sound: Sound) {
  return sound.mode ?? app.settings.defaultMode;
}

/** Press and release are both sent, so "hold" works from the mouse as it does from a hotkey. */
export function press(sound: Sound) {
  attempt(call("play", { sound: sound.id })).then(wake);
}

/** What to call something that is playing: not everything is in the library. */
export function playingTitle(item: Playing): string {
  if (item.sound === STUDIO) return t("tab.editor");
  return app.byId.get(item.sound)?.title ?? t("sound.preview");
}

/** Every copy of a sound that is playing. */
export function pauseSound(id: Id, paused: boolean) {
  app.playing = app.playing.map((item) => (item.sound === id ? { ...item, paused } : item));
  for (const item of app.playing) if (item.sound === id) attempt(call("pause", { id: item.id, paused }));
}

export function stopSound(id: Id) {
  for (const item of app.playing) if (item.sound === id) attempt(call("stop", { id: item.id }));
}

export function release(sound: Sound) {
  if (effectiveMode(sound) === "hold") call("release", { sound: sound.id }).catch(() => {});
}

// Voice helpers

export async function chooseVoice(id: Id) {
  const on = id !== "clean";
  app.voice = { ...app.voice, current: id, on };
  await attempt(call("set_voice", { id }).then(() => call("set_voice_on", { on })));
}

export async function toggleVoice(on = !app.voice.on) {
  if (on && !app.voice.current) {
    app.page = "voices";
    return;
  }
  app.voice = { ...app.voice, on };
  await attempt(call("set_voice_on", { on }));
}

export function setQuick(change: Partial<Quick>) {
  app.quick = { ...app.quick, ...change };
  call("set_quick", { quick: app.quick }).catch(() => {});
  wake();
}

export async function toggleHearSelf(on = !app.voice.hearSelf) {
  app.voice = { ...app.voice, hearSelf: on };
  await attempt(call("set_hear_self", { on }));
  wake();
}
