// Stands in for the Rust side when the interface runs in a plain browser during development.

import type { Boot, Collection, Commands, EffectSpec, Events, Levels, MixerProgram, Playing, Settings, Sound, Voice } from "./api";
import presets from "../../../crates/dsp/presets/voices.json";
import clips from "../../../crates/dsp/presets/clips.json";
import { djTable } from "./mockDj";
import { queueTable } from "./mockQueue";
import { NEUTRAL } from "./quick";
import { studioTable } from "./mockStudio";

const params = new URLSearchParams(location.search);

const settings: Settings = {
  onboarded: !params.has("welcome"),
  seen: params.has("tips") ? [] : ["voices", "mixer", "discover", ...(params.has("newer") ? [] : ["decks", "mashup"]), "dj"],
  language: params.get("lang") ?? "en",
  input: null, output: null, route: "direct", virtualOutput: null,
  monitorVolume: 0.7, micVolume: 1, voiceVolume: 1, matchLoudness: true, targetLoudness: -16,
  muteVoiceWhilePlaying: false, duckSounds: 0, stopFade: 60,
  noiseFilter: (params.get("noise") as Settings["noiseFilter"]) ?? "off", noiseStrength: 1, noiseSilence: false,
  defaultMode: "restart", soloByDefault: false, autoTalk: false, talkKey: null,
  hotkeysEnabled: true, stopKey: "Numpad0", voiceKey: "F8", hearSelfKey: null, randomKey: null,
  nextVoiceKey: null, previousVoiceKey: null, muteSoundsKey: null, muteMicKey: null, showKey: null, queueNextKey: null, queuePreviousKey: null, queuePauseKey: null,
  theme: (params.get("theme") as Settings["theme"]) ?? "dark", accent: 9,
  padSize: (params.get("size") as Settings["padSize"]) ?? "medium",
  padStyle: (params.get("style") as Settings["padStyle"]) ?? "tile",
  showHotkeys: true, reduceMotion: false, autostart: false, startHidden: true, closeToTray: true,
  sleepWhenMinimized: true, checkUpdates: true, remote: true, remotePort: 7920, profiles: [],
};

const TITLES: [string, string, number, string[]][] = [
  ["Air horn", "📯", 2.1, ["memes"]], ["Bonk", "🔨", 0.4, ["memes"]], ["Sad trombone", "🎺", 3.4, ["memes", "fails"]],
  ["Crickets", "🦗", 6.2, ["fails"]], ["Dramatic sting", "😱", 2.8, ["react"]], ["Level up", "⭐", 1.6, ["games"]],
  ["Ba dum tss", "🥁", 2.2, ["memes"]], ["Wrong answer", "❌", 1.1, ["fails"]], ["Record scratch", "💿", 0.9, ["react"]],
  ["Slow clap", "👏", 7.5, ["react"]], ["Boing", "🐸", 0.8, ["memes"]], ["Suspense heartbeat", "💖", 8, ["react"]],
  ["Laser", "🔫", 0.6, ["games"]], ["Slide whistle", "🛝", 1.4, ["fails"]], ["Elevator music, the long version", "🎵", 154, ["music"]],
  ["Crowd goes wild", "🎉", 5.5, ["react"]], ["Alarm clock", "⏰", 4, ["memes"]], ["Goat", "🐐", 1.2, ["memes"]],
  ["Victory fanfare", "🏆", 5, ["games"]], ["Rubber duck", "🦆", 0.5, ["memes"]], ["Lo-fi loop to study to", "🎹", 122, ["music"]],
  ["Thunder", "⚡", 6, []], ["Door creak", "👻", 3, []], ["Police siren", "🚨", 4.6, ["memes"]],
];

function bars(seed: number): number[] {
  let value = seed * 7919 + 13;
  return Array.from({ length: 96 }, (_, at) => {
    value = (value * 16807) % 2147483647;
    const decay = Math.exp((-at / 96) * ((seed % 4) + 0.6)) * (0.75 + 0.25 * Math.sin(at / (3 + (seed % 7))));
    return Math.round(255 * Math.min(1, decay * (0.4 + (0.6 * value) / 2147483647)));
  });
}

const amount = Number(params.get("sounds") ?? TITLES.length);
let sounds: Sound[] = Array.from({ length: amount }, (_, at) => {
  const [title, emoji, duration, collections] = TITLES[at % TITLES.length];
  return {
    id: `s${at}`, title: at < TITLES.length ? title : `${title} ${at}`, duration, bars: bars(at + 1), color: params.has("mix") ? at % 12 : null, emoji,
    collections, favorite: at % 7 === 0, volume: 1, mode: null, solo: false, target: null,
    hotkey: at < 9 ? `Numpad${at + 1}` : at === 11 ? "Ctrl+Shift+KeyH" : null, edit: null,
    source: at % 3 ? null : { id: "myinstants", url: "https://www.myinstants.com/", author: null, license: null },
    added: 1e12 - at * 1000, plays: (at * 13) % 40, lastPlayed: null, project: null, before: null,
  };
});
const collections: Collection[] = [
  { id: "memes", name: "Memes", color: 9, emoji: "😂", hotkey: null }, { id: "react", name: "Reactions", color: 7, emoji: "👏", hotkey: null },
  { id: "fails", name: "Fails", color: 0, emoji: "💀", hotkey: null }, { id: "games", name: "Games", color: 4, emoji: "🎮", hotkey: null },
  { id: "music", name: "Music", color: 2, emoji: "🎵", hotkey: null },
  ...Array.from({ length: Number(params.get("shelves") ?? 0) }, (_, at) => ({ id: `more${at}`, name: `Collection ${at + 1}`, color: at % 12, emoji: null, hotkey: null })),
];

const spec = (kind: string, name: string, group: string, list: [string, string, number, number, number, string, number?][]): EffectSpec => ({
  kind, name, about: name, group,
  params: list.map(([id, label, min, max, value, unit, step]) => ({ id, name: label, min, max, default: value, step: step ?? (max > 50 ? 1 : 0.1), unit, scale: unit === "Hz" && max > 1000 ? "log" : "linear", choices: [] })),
});
const effects: EffectSpec[] = [
  spec("pitch", "Pitch", "Pitch", [["pitch", "Pitch", -24, 24, 0, "st"], ["formant", "Formant", -12, 12, 0, "st"]]),
  spec("reverb", "Reverb", "Space", [["size", "Size", 0, 100, 50, "%"], ["mix", "Mix", 0, 100, 30, "%"]]),
  spec("distortion", "Distortion", "Dirt", [["drive", "Drive", 0, 40, 12, "dB"], ["mix", "Mix", 0, 100, 100, "%"]]),
  spec("eq", "Equalizer", "Tone", [["low", "Low cut", 20, 2000, 120, "Hz"], ["high", "High cut", 1000, 20000, 8000, "Hz"]]),
];

const voices: Voice[] = (presets as unknown as Voice[]).map((voice) => ({
  ...voice, chain: voice.chain.map((effect) => ({ ...effect, enabled: true, params: effect.params ?? {} })),
  custom: false, changed: false, favorite: false, hotkey: null,
}));

const handlers = new Map<string, ((payload: never) => void)[]>();
export function onMock<K extends keyof Events>(event: K, handle: (payload: Events[K]) => void) {
  handlers.set(event, [...(handlers.get(event) ?? []), handle as never]);
  return () => {};
}
function emit<K extends keyof Events>(event: K, payload: Events[K]) {
  handlers.get(event)?.forEach((handle) => handle(payload as never));
}

addEventListener("heavy", () => emit("heavy", null));

let playing: (Playing & { at: number })[] = [];
const queue = queueTable({
  sounds: () => sounds,
  start: (sound) => {
    const id = nextId++;
    playing = [...playing, { id, sound: sound.id, position: 0, duration: sound.duration, paused: false, looping: false, at: now() }];
    emit("playing", advance());
    return id;
  },
  stop: (id) => { playing = playing.filter((item) => item.id !== id); emit("playing", advance()); },
  pause: (id, paused) => { playing = playing.map((item) => (item.id === id ? { ...item, paused } : item)); emit("playing", advance()); },
  position: (id) => advance().find((item) => item.id === id)?.position ?? 0,
  emit,
});
let voice: Boot["voice"] = { on: params.has("voice"), current: params.get("voice") || "clean", hearSelf: false };
let quick: Boot["quick"] = params.has("quick") ? { ...NEUTRAL, pitch: 5, size: 45, echo: 35, invert: true } : NEUTRAL;
let nextId = 1;
let filterReady = !params.has("nofilter");
let toolsReady = !params.has("notools");
/** MyInstants is the only one that needs no download. */
const needTools = (source: string) => { if (!toolsReady && source !== "myinstants") throw { kind: "needsTools" }; };
let mixerState: Boot["mixer"] = { micMuted: false, soundsMuted: false, sharing: [] };
const program = (id: string, name: string, volume: number, active = true): MixerProgram => ({ id, name, volume, muted: false, level: 0, active, output: null, shared: null, effect: null });
const programs = [program("discord", "Discord", 1), program("chrome", "Google Chrome", 0.6), program("spotify", "Spotify", 0.35), program("game", "Counter-Strike 2", 0.8), program("steam", "Steam Client WebHelper", 1, false), program("system", "system", 0.5, false)];
const master = { volume: 0.62, muted: false, level: 0 };
const programOf = (id: string) => programs.find((item) => item.id === id)!;
const setMixer = (change: Partial<Boot["mixer"]>) => { mixerState = { ...mixerState, ...change }; emit("mixer", mixerState); };
const now = () => performance.now() / 1000;

function advance(): Playing[] {
  const moved = playing.map((item) => (item.paused ? { ...item, at: now() - item.position } : { ...item, position: now() - item.at }));
  playing = moved.filter((item) => item.position < item.duration);
  for (const item of moved) if (!playing.includes(item)) queue.ended(item.id);
  return playing;
}

function levels(): Levels {
  const talk = Math.max(0, Math.sin(now() * 7) * Math.sin(now() * 1.7)) * 0.4;
  return { mic: talk, voice: talk, sounds: playing.length ? 0.4 : 0, monitor: 0, effectDelay: 0.02, capturing: true };
}

const hit = (at: number, source: string) => ({
  source, id: String(at), title: `${TITLES[at % TITLES.length][0]}${at % 3 ? "" : " sound effect"}`, author: at % 2 ? "Someone" : null,
  duration: TITLES[at % TITLES.length][2], pageUrl: `https://example.com/${at}`, audioUrl: null, thumbnail: null, license: at % 5 ? null : "CC0",
});

const table: { [K in keyof Commands]?: (args: Commands[K][0]) => unknown } = {
  boot: () => ({
    version: "0.1.0", platform: "windows", sounds, collections, ...queue.boot(), voices, effects, clipPresets: clips, settings,
    devices: { inputs: [{ id: "a", name: "Microphone (USB headset)", isDefault: true, isVirtual: false }], outputs: [{ id: "b", name: "Headphones (USB headset)", isDefault: true, isVirtual: false }, { id: "c", name: "CABLE Input", isDefault: false, isVirtual: true }] },
    mic: { supported: true, attached: !params.has("unset"), outdated: false, everywhere: !params.has("skip"), live: !params.has("unset") && !params.has("skip") }, voice, quick, mixer: mixerState,
    update: params.has("update") ? { version: "0.2.0", notes: "Downloads are much faster.\nCollections update at once." } : null,
    portable: params.has("portable"), timing: params.has("timing"),
  }),
  mark_time: ({ step, at }) => console.info(Math.round(at - performance.timeOrigin), step),
  tick: () => ({ levels: levels(), playing: advance(), live: !params.has("skip") }),
  ...queue.table,
  play: ({ sound }) => {
    const found = sounds.find((item) => item.id === sound)!;
    playing = [...playing.filter((item) => item.sound !== sound), { id: nextId++, sound, position: 0, duration: found.duration, paused: false, looping: false, at: now() }];
    emit("playing", advance());
  },
  try_play: async ({ edit, from: at }) => {
    await new Promise((resolve) => setTimeout(resolve, 200));
    const [from, to] = [edit.start, edit.end ?? 8];
    playing = [...playing.filter((item) => item.sound !== "try-edit"), { id: nextId++, sound: "try-edit", position: at || from, duration: to, paused: false, looping: false, at: now() - (at || from) }];
    emit("playing", advance());
  },
  try_change: ({ edit }) => console.info("change", edit.pitch, edit.speed, edit.effects.length),
  ...djTable(emit, (sound, duration, from = 0) => {
    playing = [...playing.filter((item) => item.sound !== sound), { id: nextId++, sound, position: from, duration, paused: false, looping: false, at: now() - from }];
    emit("playing", advance());
  }),
  ...studioTable((duration, position) => {
    playing = [...playing.filter((item) => item.sound !== "studio"), { id: nextId++, sound: "studio", position, duration, paused: false, looping: false, at: now() - position }];
    emit("playing", advance());
  }, emit),
  seek: ({ id, seconds }) => { playing = playing.map((item) => (item.id === id ? { ...item, position: seconds, at: now() - seconds } : item)); emit("playing", advance()); },
  stop: ({ id }) => { queue.stopped(id); playing = playing.filter((item) => item.id !== id); emit("playing", advance()); },
  pause: ({ id, paused }) => { if (queue.paused(id, paused)) return; playing = playing.map((item) => (item.id === id ? { ...item, paused } : item)); emit("playing", advance()); },
  stop_all: () => { queue.stopped(null); playing = []; emit("playing", []); },
  update_settings: ({ patch }) => Object.assign(settings, patch) && { ...settings },
  update_sound: ({ id, patch }) => { sounds = sounds.map((item) => (item.id === id ? { ...item, ...patch } : item)); return sounds.find((item) => item.id === id); },
  waveform: ({ count }) => ({ duration: 8, bars: Array.from({ length: count }, (_, at) => Math.abs(Math.sin(at / 9) * Math.sin(at / 71) * Math.sin(at / 3.1)) * 0.9 + 0.03) }),
  set_voice: ({ id }) => { voice = { ...voice, current: id, on: id !== "clean" }; emit("voice", voice); },
  set_voice_on: ({ on }) => { voice = { ...voice, on }; emit("voice", voice); },
  set_quick: (args) => void (quick = args.quick),
  keep_quick: ({ voice: base }) => {
    const saved: Voice = { ...base, id: `own${nextId++}`, custom: true, changed: false };
    voices.push(saved);
    quick = NEUTRAL;
    voice = { ...voice, current: saved.id, on: true };
    emit("voices", [...voices]); emit("quick", quick); emit("voice", voice);
    return saved;
  },
  save_voice: ({ voice: base }) => {
    const saved: Voice = { ...base, id: base.id || `own${nextId++}` };
    const at = voices.findIndex((item) => item.id === saved.id);
    if (at < 0) voices.push(saved);
    else voices[at] = saved;
    emit("voices", [...voices]);
    return saved;
  },
  set_hear_self: ({ on }) => { voice = { ...voice, hearSelf: on }; emit("voice", voice); },
  sources: () => [["myinstants", "MyInstants"], ["youtube", "YouTube"], ["tiktok", "TikTok"], ["soundcloud", "SoundCloud"], ["voicemod", "Voicemod"], ["youtubemusic", "YouTube Music"], ["spotify", "Spotify"], ["tidal", "TIDAL"], ["deezer", "Deezer"]].map(([id, name]) => ({ id, name, hasTrending: true })),
  search: ({ source, page }) => needTools(source) ?? ({ hits: Array.from({ length: 20 }, (_, at) => hit(at + page * 20, source)), next: page < 5 ? page + 1 : null }),
  trending: ({ source, page }) => needTools(source) ?? ({ hits: Array.from({ length: 20 }, (_, at) => hit(at + page * 20, source)), next: page < 5 ? page + 1 : null }),
  draft_from_hit: async ({ hit }) => {
    await new Promise((done) => setTimeout(done, 700));
    return { id: `draft${hit.id}`, title: hit.title, duration: 8, bars: bars(4), source: null };
  },
  play_draft: ({ id }) => {
    playing = [...playing.filter((item) => item.sound !== id), { id: nextId++, sound: id, position: 0, duration: 60, paused: false, looping: false, at: now() }];
    emit("playing", advance());
  },
  add_draft: ({ id, options }) => {
    const sound: Sound = { ...sounds[0], id: `new${nextId++}`, title: options.title ?? id, hotkey: null, added: Date.now(), ...(options.collections ? { collections: options.collections } : {}) };
    sounds = [...sounds, sound];
    emit("library", { sounds, collections });
    return sound;
  },
  create_collection: ({ name, color, emoji }) => {
    const made = { id: `c${nextId++}`, name, color, emoji, hotkey: null };
    collections.push(made);
    emit("library", { sounds, collections: [...collections] });
    return made;
  },
  draft_from_file: ({ path }) => ({ id: "draft", title: path, duration: 8, bars: bars(4), source: null }),
  install_tools: async () => {
    for (let step = 0; step <= 20; step++) { emit("tools", step / 20); await new Promise((done) => setTimeout(done, 80)); }
    toolsReady = true;
    return { ytdlp: "2026.12.12", jsRuntime: "deno", ready: true };
  },
  resolve_link: () => needTools("spotify") ?? ({ service: "Spotify", kind: "playlist", title: "Party bangers", thumbnail: null, truncated: true, tracks: Array.from({ length: 100 }, (_, at) => ({ title: `Song number ${at + 1}`, artist: "The Band", duration: 180 + at, thumbnail: null, hit: null })) }),
  tools_status: () => ({ ytdlp: "2026.12.12", jsRuntime: "deno", ready: true }),
  detect_apps: () => [{ app: "Soundpad", path: "x", count: 214 }],
  devices: () => (table.boot!({}) as Boot).devices,
  mic_status: () => (table.boot!({}) as Boot).mic,
  attach_mic: () => ({ supported: true, attached: true, outdated: false, everywhere: false, live: false }),
  find_bypass: () => params.has("skip") ? { program: "Discord", discord: true, microphone: params.get("skip") === "other" ? { id: "usb", name: "USB Microphone" } : null } : null,
  open_discord: () => {},
  has_strong_filter: () => filterReady,
  install_strong_filter: async () => {
    for (let step = 0; step <= 20; step++) { emit("filter", step / 20); await new Promise((done) => setTimeout(done, 150)); }
    filterReady = true;
  },
  check_mic: () => params.get("check") ?? "works",
  mixer: () => {
    const beat = (at: number) => Math.abs(Math.sin(now() * (3 + at)) * Math.sin(now() * 1.3 + at));
    return {
      supported: !params.has("nomixer"),
      master: params.has("nomixer") ? null : { ...master, level: beat(1) * master.volume },
      programs: params.has("nomixer") ? [] : programs.map((item, at) => ({ ...item, level: item.active && !item.muted ? Math.min(1, beat(at) * item.volume) : 0 })),
    };
  },
  mute_mic: ({ on }) => setMixer({ micMuted: on }),
  mute_sounds: ({ on }) => setMixer({ soundsMuted: on }),
  set_program_volume: ({ id, volume }) => void (programOf(id).volume = volume),
  set_program_muted: ({ id, muted }) => void (programOf(id).muted = muted),
  set_program_effect: ({ id, effect }) => void (programOf(id).effect = effect),
  set_program_output: ({ id, output }) => void (programOf(id).output = output),
  share_program: ({ id, level }) => { programOf(id).shared = level; setMixer({ sharing: programs.filter((item) => item.shared !== null).map((item) => item.name) }); },
  set_master: ({ volume, muted }) => { if (volume !== null) master.volume = volume; if (muted !== null) master.muted = muted; },
  program_icon: () => new ArrayBuffer(0),
  update_sounds: ({ ids, patch }) => { sounds = sounds.map((item) => (ids.includes(item.id) ? { ...item, ...patch } : item)); emit("library", { sounds, collections }); },
  assign: ({ ids, collection, on }) => { sounds = sounds.map((item) => (ids.includes(item.id) ? { ...item, collections: [...item.collections.filter((id) => id !== collection), ...(on ? [collection] : [])] } : item)); emit("library", { sounds, collections }); },
  delete_sounds: ({ ids }) => { sounds = sounds.filter((item) => !ids.includes(item.id)); },
  apply_edit: ({ id, edit }) => { sounds = sounds.map((item) => (item.id === id ? { ...item, edit } : item)); return sounds.find((item) => item.id === id); },
  duplicate_sounds: ({ ids }) => {
    const copies: Sound[] = [];
    sounds = sounds.flatMap((item) => {
      if (!ids.includes(item.id)) return [item];
      copies.push({ ...item, id: `copy${nextId++}`, title: `${item.title} 2`, hotkey: null });
      return [item, copies.at(-1)!];
    });
    emit("library", { sounds, collections });
    return copies;
  },
  take_opened: () => (params.has("pack") ? ["C:\\Memes.yappack"] : []),
  read_pack: () => ({ name: "Memes", color: 9, emoji: "😂", size: 8.4e6, sounds: TITLES.map(([title, emoji, duration]) => ({ title, emoji, duration })) }),
  add_pack: () => ({ collection: "memes", adding: TITLES.length, job: table.start_import!({ items: TITLES as never }) }),
  remote_info: () => ({ running: true, urls: ["http://192.168.0.20:7920/?key=x"], qr: null, clients: 1 }),
  storage: () => ({ sounds: 48e6, cache: 2e6, path: "C:\\Users\\you\\AppData\\Roaming\\Yapdeck" }),
  running_programs: () => [{ program: "game.exe", title: "Game" }],
  start_import: ({ items }) => {
    let done = 0;
    const timer = setInterval(() => {
      done = Math.min(items.length, done + 3);
      emit("import", { job: "job", done, total: items.length, failed: done > 20 ? [{ title: "Song number 7", error: { kind: "notFound" } }] : [], current: `Song number ${done}`, finished: done === items.length });
      if (done === items.length) clearInterval(timer);
    }, 150);
    return "job";
  },
};

export async function mock(command: keyof Commands, args: unknown): Promise<unknown> {
  await new Promise((done) => setTimeout(done, 30));
  return structuredClone(await (table[command] as ((args: unknown) => unknown) | undefined)?.(args));
}
