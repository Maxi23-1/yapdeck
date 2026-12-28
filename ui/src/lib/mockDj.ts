// The decks' part of the stand-in for the Rust side. It moves, but it makes no sound.

import { EFFECTS, STYLES, type Action, type DeckState, type DjSong, type DjState, type Section, type Sheet, type Side, type Weave } from "../dj/api";
import { front, nextDeck } from "../dj/rules";
import type { Commands, Events } from "./api";
import { mashupTable } from "./mockMashup";

const params = new URLSearchParams(location.search);
type Emit = <K extends keyof Events>(event: K, payload: Events[K]) => void;

const SONGS: [string, string, number, number, number, boolean][] = [
  ["Midnight Pretenders", "Tomoko", 252, 112, 9, true], ["Neon Rush", "Kid Circuit", 214, 124, 0, false], ["Paper Planes at Dawn", "Lola Vega", 198, 126, 7, false],
  ["Gasolina de Noche", "Los del Patio", 187, 96, 2, true], ["Glasshouse", "Mira & The Moth", 241, 122, 4, true], ["Warehouse 9", "Dekko", 366, 128, 5, true],
  ["Verano en Loop", "Sol Naranja", 205, 100, 11, false], ["Half Moon Bay", "Oceans Apart", 224, 87, 6, true], ["Static Love", "Kid Circuit", 233, 125, 7, true],
  ["Tambores", "Colectivo Raíz", 276, 118, 9, true], ["Ultraviolet (Extended Mix)", "Nova Kane", 398, 130, 2, false], ["Late Checkout", "The Lobby", 191, 104, 4, false],
  ["Rooftop Weather", "June Park", 219, 120, 0, false], ["Basement Tape 04", "Dekko", 305, 132, 10, true],
];

let hasStems = params.has("stems");
let songs: DjSong[] = params.has("empty") ? [] : SONGS.map(([title, artist, duration, bpm, tonic, minor], at) => ({
  id: `song${at}`, title, artist, place: at % 3 === 1 ? { type: "file", path: `C:\\Music\\${title}.mp3` } : { type: "own", ext: "mp3" }, source: null, take: 0, duration, added: 1000 - at, heard: at === 13 ? 0 : 1, bpm, key: { tonic, minor },
  sure: at === 7 ? 0.2 : 0.9, energy: 0.6 + (at % 4) / 10, cues: at ? [] : [16, 48.4, null, null], split: at % 5 === 0, broken: false, edit: null,
}));
let queue = params.has("empty") ? [] : ["song4", "song8", "song2"];

const LABELS: [Section["label"], number, number][] = [["intro", 8, 0.3], ["verse", 16, 0.55], ["build", 8, 0.7], ["peak", 16, 1], ["break", 8, 0.35], ["verse", 16, 0.6], ["build", 8, 0.75], ["peak", 16, 0.98], ["outro", 99, 0.3]];

function sheetOf(id: string): Sheet {
  const song = songs.find((song) => song.id === id)!;
  const beat = 60 / song.bpm;
  const sections: Section[] = [];
  let from = 0.4;
  for (const [label, bars, energy] of LABELS) {
    const to = Math.min(song.duration, from + bars * 4 * beat);
    if (to > from) sections.push({ from, to, energy, voice: 0.4, label });
    from = to;
  }
  return {
    id, duration: song.duration, bpm: song.bpm, beats: Array.from({ length: Math.floor((song.duration - 0.4) / beat) }, (_, at) => 0.4 + at * beat), downbeat: 0,
    sure: song.sure, start: 0.4, end: song.duration, sections, columns: 150,
  };
}

function waveOf(id: string): ArrayBuffer {
  const sheet = sheetOf(id);
  const beat = 60 / sheet.bpm;
  const seed = Number(id.slice(4)) * 1.7;
  const bytes = new Uint8Array(Math.floor(sheet.duration * 150) * 3);
  let part = 0;
  for (let at = 0; at < bytes.length / 3; at++) {
    const time = at / 150;
    while (part < sheet.sections.length - 1 && time >= sheet.sections[part].to) part++;
    const { energy } = sheet.sections[part];
    const since = (time - 0.4) / beat;
    const phase = ((since % 1) + 1) % 1;
    const wobble = Math.abs(Math.sin(at * 12.9898 + seed) * 43758.5453) % 1;
    const kick = energy > 0.4 ? Math.exp(-phase * 5) : 0;
    const bass = energy * 0.5 * (0.6 + 0.4 * Math.sin(since * 1.57 + seed));
    const snare = Math.floor(since) % 2 && energy > 0.5 ? Math.exp(-phase * 7) : 0;
    const hat = energy * Math.exp(-((phase * 2 + 1) % 1) * 6) * 0.6;
    bytes[at * 3] = 235 * Math.min(1, Math.max(kick, bass));
    bytes[at * 3 + 1] = 235 * Math.min(1, energy * (0.35 + 0.4 * Math.abs(Math.sin(since * 0.8 + seed))) * (0.7 + 0.3 * wobble) + snare * 0.4);
    bytes[at * 3 + 2] = 235 * Math.min(1, hat * (0.7 + 0.3 * wobble) + snare * 0.7 + 0.06 * energy);
  }
  return bytes.buffer;
}

const deck = (id: string | null, at: number, playing: boolean): DeckState => {
  const song = songs.find((song) => song.id === id);
  return {
    track: song?.id ?? null, at, ghost: null, playing: playing && !!song, touched: false, speed: 1, tempo: 1, bpm: song?.bpm ?? 0, beat: 0, sync: true, lock: true, semitones: 0,
    cue: 0.4, cues: [...(song?.cues ?? []), ...Array(8).fill(null)].slice(0, 8), looped: null, loopBeats: 4, volume: 1, bands: [1, 1, 1], sweep: 0, parts: [1, 1, 1, 1], trim: 1, preview: false,
    effects: EFFECTS.map(() => [false, 0.5]), effectBeats: 1, level: 0, split: song?.split ?? false, grid: 1, look: null, chain: false,
  };
};

const fresh = params.has("fresh") || params.has("empty");
const four = params.has("four");
const state: DjState = {
  decks: [
    deck(fresh ? null : "song5", 118, true), deck(fresh ? null : "song0", 29.6, params.has("both") || params.has("weave")),
    deck(four && !fresh ? "song10" : null, 61, params.has("weave")), deck(four && !fresh ? "song8" : null, 44, params.has("weave")),
  ],
  count: four ? 4 : 2, late: 0, fader: params.has("both") ? 0.4 : 0, sharp: false, master: 1, level: 0, quantize: true, blend: null,
  auto: { on: params.has("auto"), highlights: false, style: null, wants: null, leaves: params.has("auto") ? 190 : null }, tension: null, landing: null, dropKind: "riser",
  weave: null, mashup: null, pads: [], toOthers: false, muted: false, recording: null,
};
let time = performance.now();
let taped = 0;
let turns = 0;
/** Seconds since a drop was let go. */
let hit: number | null = null;

/** Who gives what. Everybody gets a turn, and nobody gives everything. */
function takeTurns(): Weave {
  const there = state.decks.flatMap((deck, side) => (deck.track && side < state.count ? [side as Side] : []));
  const turn = turns++;
  const give = (at: number) => there[(at * (there.length > 2 ? 1 : at % 2 ? 1 : 2) + turn) % there.length] ?? null;
  return { parts: [give(0), give(1), give(2), give(3)], left: 32 };
}
if (params.has("weave")) state.weave = takeTurns();

const ghost = [0, 0, 0, 0];
const trick: ("reverse" | "scratch" | null)[] = [null, null, null, null];

/** Lets the time pass that has gone by since the last look. */
function move() {
  const now = performance.now();
  const seconds = (now - time) / 1000;
  time = now;
  for (const deck of state.decks) {
    if (!deck.playing) {
      deck.level = 0;
      continue;
    }
    ghost[state.decks.indexOf(deck)] += seconds * deck.tempo;
    if (deck.touched) continue;
    const does = trick[state.decks.indexOf(deck)];
    if (does) {
      deck.speed = does === "reverse" ? -deck.tempo : 3 * Math.sin(now / 40);
      deck.at += seconds * deck.speed;
      continue;
    }
    deck.at += seconds * deck.tempo;
    if (deck.looped && deck.at > deck.looped[1]) deck.at -= deck.looped[1] - deck.looped[0];
    deck.speed = deck.tempo;
    const phase = ((deck.at - 0.4) * deck.bpm) / 60;
    deck.level = 0.35 + 0.5 * Math.exp(-(phase % 1) * 5);
  }
  state.level = Math.max(...state.decks.map((deck) => deck.level));
  if (state.tension !== null) state.tension = Math.min(1, state.tension + seconds / 4);
  if (hit !== null) {
    hit += seconds;
    state.landing = hit < 2.5 ? null : (hit - 2.5) / 4;
    if (hit > 6.5) hit = state.landing = null;
  }
  if (state.mashup?.playing) state.mashup.at += seconds;
  if (state.weave && (state.weave.left -= seconds * 2) <= 0) state.weave = takeTurns();
  if (state.recording !== null) state.recording += seconds;
  const { blend } = state;
  if (blend) {
    const beats = (seconds * state.decks[blend.from].bpm) / 60;
    if (blend.wait > 0) blend.wait = Math.max(0, blend.wait - beats);
    else {
      const other = state.decks[blend.to];
      if (!other.playing) Object.assign(other, { playing: true, tempo: state.decks[blend.from].bpm / other.bpm });
      blend.at = Math.min(1, blend.at + beats / blend.beats);
      if ((blend.from + blend.to) % 2) state.fader = blend.from % 2 ? 1 - blend.at : blend.at;
      state.decks[blend.from].bands[0] = blend.at > 0.5 ? 0 : 1;
      other.bands[0] = blend.at > 0.5 ? 1 : 0;
      if (blend.at === 1) {
        Object.assign(state.decks[blend.from], { playing: false, bands: [1, 1, 1] });
        state.blend = null;
      }
    }
  }
}

function act(action: Action) {
  move();
  const on = "deck" in action ? state.decks[action.deck] : state.decks[0];
  switch (action.do) {
    case "play": case "toggle": on.playing = !on.playing && !!on.track; break;
    case "pause": on.playing = false; break;
    case "seek": on.at = action.at; break;
    case "drag": on.at += action.by; break;
    case "touch": on.touched = true; ghost[action.deck] = on.at; break;
    case "letGo": {
      on.touched = false;
      if (action.slip) on.at = ghost[action.deck];
      break;
    }
    case "decks": {
      state.count = action.count;
      if (action.count === 2) for (const side of [2, 3]) state.decks[side].playing = false;
      break;
    }
    case "weave": {
      for (const deck of state.decks) if (action.on && deck.track) deck.playing = true;
      state.weave = action.on ? takeTurns() : null;
      break;
    }
    case "skip": on.at += (action.beats * 60) / on.bpm; break;
    case "sync": on.sync = action.on; break;
    case "lock": on.lock = action.on; break;
    case "preview": on.preview = action.on; break;
    case "tempo": Object.assign(on, { tempo: action.value, sync: false }); break;
    case "reverse": case "scratch": {
      if (action.on) ghost[action.deck] = on.at;
      else if (on.playing) on.at = ghost[action.deck];
      trick[action.deck] = action.on ? action.do : null;
      break;
    }
    case "volume": on.volume = action.value; break;
    case "sweep": on.sweep = action.value; break;
    case "pitch": on.semitones = action.semitones; break;
    case "band": on.bands[action.band] = action.value; break;
    case "part": on.parts[action.part] = action.value; break;
    case "loop": case "roll": on.looped = action.beats ? [on.at, on.at + (action.beats * 60) / on.bpm] : null; break;
    case "loopSize": on.loopBeats = action.beats; break;
    case "hot": on.cues[action.index] === null ? (on.cues[action.index] = on.at) : (on.at = on.cues[action.index]!); break;
    case "clearHot": on.cues[action.index] = null; break;
    case "effect": on.effects[EFFECTS.indexOf(action.effect)] = [action.on ?? on.effects[EFFECTS.indexOf(action.effect)][0], action.amount ?? 0.5]; break;
    case "unload": state.decks[action.deck] = deck(null, 0, false); break;
    case "fader": state.fader = action.value; break;
    case "master": state.master = action.value; break;
    case "auto": state.auto = { ...state.auto, on: action.on, leaves: action.on ? on.at + 40 : null }; break;
    case "highlights": state.auto.highlights = action.on; break;
    case "drop": {
      state.dropKind = action.kind ?? state.dropKind;
      state.tension = action.down ? 0 : null;
      state.landing = null;
      hit = action.down ? null : 0;
      break;
    }
    case "mix": {
      const to = action.to ?? nextDeck(state, null, []);
      if (state.blend) state.blend.wait = 0;
      else if (to !== null) state.blend = { style: action.style ?? STYLES[Math.floor(Math.random() * STYLES.length)], from: front(state), to, at: 0, wait: 4, beats: 16 };
      break;
    }
    case "cancelMix": state.blend = null; break;
    case "stopPads": state.pads = []; break;
  }
}

/** Heard again after something about it has changed. */
function changed(id: string, change: Partial<DjSong>): DjSong {
  songs = songs.map((song) => (song.id === id ? { ...song, ...change } : song));
  const song = songs.find((song) => song.id === id);
  if (!song) throw { kind: "notFound" };
  return song;
}

const pause = (time: number) => new Promise((done) => setTimeout(done, time));

export const djTable = (emit: Emit, start: (sound: string, duration: number, from?: number) => void): { [K in keyof Commands]?: (args: Commands[K][0]) => unknown } => ({
  dj_crate: () => ({ songs, queue, endless: false, toOthers: false }),
  dj_state: () => (move(), state),
  dj: ({ action }) => act(action),
  dj_set_queue: (args) => void (queue = args.queue),
  dj_arrange: ({ ids }) => [...ids].reverse(),
  dj_sheet: ({ id }) => sheetOf(id),
  dj_wave: ({ id }) => waveOf(id),
  dj_load: async ({ deck: side, id }) => {
    await pause(500);
    if (params.has("fail")) throw { kind: "io" };
    move();
    state.decks[side] = deck(id, 0.4, false);
  },
  dj_add_hit: ({ hit }) => ({ ...songs[0], id: `got${hit.id}`, title: hit.title, artist: hit.author, source: { id: hit.source, url: hit.pageUrl, author: hit.author } }),
  dj_pad: ({ id }) => {
    state.pads = [...state.pads, id];
    setTimeout(() => (state.pads = state.pads.filter((other) => other !== id)), 900);
  },
  dj_to_others: ({ on }) => void (state.toOthers = on),
  dj_record: () => void (state.recording = 0),
  dj_stop_recording: () => {
    taped = state.recording ?? 0;
    state.recording = null;
    return taped + 0.1;
  },
  ...mashupTable(emit, state, () => songs, (song) => (songs = [...songs, song])),
  dj_rename: ({ id, title, artist }) => changed(id, { title, artist }),
  dj_remove: ({ ids }) => {
    songs = songs.filter((song) => !ids.includes(song.id));
    queue = queue.filter((id) => !ids.includes(id));
  },
  dj_song_pace: ({ id, twice }) => {
    const bpm = songs.find((song) => song.id === id)!.bpm * (twice ? 2 : 0.5);
    for (const deck of state.decks) if (deck.track === id) Object.assign(deck, { bpm, grid: deck.grid + 1 });
    return changed(id, { bpm });
  },
  dj_edit_song: async ({ id, edit }) => {
    await pause(400);
    const [, , whole, bpm] = SONGS[Number(id.slice(4))];
    const duration = edit ? ((edit.end ?? whole) - edit.start) / edit.speed : whole;
    setTimeout(() => emit("djSong", changed(id, { heard: 1, bpm: bpm * (edit?.speed ?? 1) })), 1800);
    return changed(id, { edit, duration, heard: 0, take: songs.find((song) => song.id === id)!.take + 1 });
  },
  dj_try_edit: async ({ id, edit }) => {
    await pause(500);
    const [, , whole] = SONGS[Number(id.slice(4))];
    start("dj-edit", ((edit.end ?? whole) - edit.start) / edit.speed);
  },
  dj_listen: ({ id }) => start("dj-song", songs.find((song) => song.id === id)!.duration, 48),
  dj_song_wave: async ({ id, count }) => {
    await pause(300);
    const [, , duration] = SONGS[Number(id.slice(4))];
    const wave = new Uint8Array(waveOf(id));
    const bars = Array.from({ length: count }, (_, at) => Math.max(...wave.subarray(...[at, at + 1].map((at) => Math.floor((at / count) * (wave.length / 3)) * 3))) / 255);
    return { duration, bars };
  },
  dj_draft_song: async ({ id }) => {
    await pause(500);
    const song = songs.find((song) => song.id === id)!;
    return { id: "draft", title: song.title, duration: song.duration, bars: [], source: null };
  },
  dj_to_studio: async () => {
    await pause(500);
    return { id: "s1" };
  },
  dj_look: ({ deck, look }) => void Object.assign(state.decks[deck], { look, chain: false }),
  dj_effects: ({ deck, effects }) => void Object.assign(state.decks[deck], { look: null, chain: effects.length > 0 }),
  dj_draft: ({ title }) => ({ id: "draft", title, duration: taped, bars: [], source: null }),
  dj_stems_ready: () => hasStems,
  dj_install_stems: async () => {
    for (let at = 0; at <= 1; at += 0.1) {
      emit("djStems", at);
      await pause(120);
    }
    hasStems = true;
  },
  dj_split: async ({ id }) => {
    for (let at = 0; at <= 1; at += 0.05) {
      emit("djSplit", { id, progress: at });
      await pause(150);
    }
    for (const deck of state.decks) if (deck.track === id) deck.split = true;
    emit("djSong", changed(id, { split: true }));
    emit("djSplit", { id, progress: null });
    return true;
  },
});
