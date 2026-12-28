// The sound editor's part of the stand-in for the Rust side.

import type { Commands, Events, Media, Project } from "./api";
import { studioDjTable } from "./mockStudioDj";

const params = new URLSearchParams(location.search);
/** `known` is how much of it has been decoded, in seconds. */
const media = new Map<string, Media & { seed: number; known: number }>();
let made = 0;

function make(name: string, duration: number, more: Partial<Media> = {}): Media {
  const item = { id: `media${++made}`, name, ext: "mp3", duration, ...more };
  media.set(item.id, { ...item, seed: made * 7.3, known: duration });
  return item;
}

/** Something that looks like speech and music. */
function level(seed: number, at: number): number {
  const phrase = Math.max(0, Math.sin(at * 1.1 + seed) + 0.55);
  const beat = 0.45 + 0.55 * Math.abs(Math.sin(at * 9.7 + seed * 3) * Math.sin(at * 2.3 + seed));
  return Math.min(0.96, phrase * beat * 0.72 + 0.015);
}

const clip = (item: Media, start: number, from: number, length: number, more = {}) => ({
  id: `clip${++made}`, name: item.name, media: item.id, start, length, from, speed: 1, pitch: 0, reverse: false,
  gain: 1, fadeIn: 0, fadeOut: 0, points: [], sweep: [], bass: [], effects: [], ...more,
});

function example(): Project {
  const [voice, music, horn] = [make("Voice message", 14), make("Party song", 42), make("Air horn", 2.1)];
  const track = (id: string, color: number, clips: ReturnType<typeof clip>[], more = {}) => ({ id, name: "", color, volume: 1, pan: 0, muted: false, solo: false, effects: [], clips, ...more });
  return {
    id: "project", name: "Party intro", sound: params.has("fresh") ? null : "s0", volume: 1, effects: [], tempo: null, media: [voice, music, horn],
    tracks: [
      track("t1", 9, [clip(voice, 0.6, 0, 5), clip(voice, 5.6, 6.2, 4.2, { speed: 1.25, effects: [{ kind: "reverb", enabled: true, params: {} }] })]),
      track("t2", 6, [clip(music, 0, 3, 13, { fadeIn: 1.4, fadeOut: 2.5, points: [[0, 1], [5, 0.5], [9, 0.5], [10, 1.2]] })], { volume: 0.6 }),
      track("t3", 2, [clip(horn, 10.2, 0, 2.1)]),
    ],
  };
}

/** As much as somebody makes in an evening. */
function big(): Project {
  const project = example();
  const [voice, first, second] = [make("Long recording", 460), make("A song from beginning to end", 213), make("Another song", 198)];
  project.media = [voice, first, second];
  project.tracks[0].clips = Array.from({ length: 64 }, (_, at) => clip(voice, at * 4.7, at * 7.05, 4.7, { speed: 1.5 }));
  project.tracks[1].clips = [0, 30, 55, 90, 130, 170].map((from, at) => clip(first, from + at * 4, from, [30, 25, 35, 40, 40, 43][at]));
  project.tracks[2].clips = [clip(second, 12, 0, 198)];
  return project;
}

/** A row of songs that wait to be mixed. */
function party(): Project {
  const project = example();
  const songs = [make("Midnight Pretenders", 74), make("Neon Rush", 82), make("Paper Planes at Dawn", 66), make("Warehouse 9", 90)];
  let at = 0;
  const row = songs.map((song) => clip(song, (at += song.duration) - song.duration, 0, song.duration));
  return { ...project, name: "Friday night", media: [...songs, project.media[2]], tracks: [{ ...project.tracks[1], volume: 1, clips: row }, { ...project.tracks[2], clips: [clip(project.media[2], 40, 0, 2.1)] }] };
}

const PROJECTS: Record<string, () => Project> = { big, songs: party };
let project: Project | null = params.has("project") ? (PROJECTS[params.get("project")!] ?? example)() : null;

/** Decodes a little at a time, to see how that looks. */
function decode(item: Media, tell: (news: Events["media"]) => void) {
  const entry = media.get(item.id)!;
  entry.known = 0;
  const timer = setInterval(() => {
    entry.known = Math.min(item.duration, entry.known + item.duration / 12);
    const isReady = entry.known >= item.duration;
    tell({ name: item.id, state: isReady ? "ready" : "growing", duration: entry.known });
    if (isReady) clearInterval(timer);
  }, 90);
  return item;
}

export const studioTable = (play: (length: number, at: number) => void, emit: <K extends keyof Events>(event: K, payload: Events[K]) => void): { [K in keyof Commands]?: (args: Commands[K][0]) => unknown } => ({
  ...studioDjTable(emit, make),
  studio_current: () => project,
  studio_new: ({ sound }) => {
    const item = sound ? make("Bonk", 6) : null;
    project = { id: `project${++made}`, name: item?.name ?? "", sound, volume: 1, effects: [], tempo: null, media: item ? [item] : [], tracks: item ? [{ ...example().tracks[0], clips: [clip(item, 0, 0, 6)] }] : [] };
    return project;
  },
  studio_open: () => (project = example()),
  studio_set: (args) => void (project = args.project),
  studio_projects: () => [{ id: "a", name: "Party intro", sound: null, duration: 13, changed: 1 }, { id: "b", name: "", sound: null, duration: 74, changed: 0 }],
  studio_add: ({ from }) => decode(make(from.type === "file" ? from.path.split(/[\\/]/).at(-1)! : "Added sound", from.type === "sound" ? 140 : 5), (news) => emit("media", news)),
  studio_overview: ({ media: id }) => {
    const { known, seed } = media.get(id)!;
    if (!known) throw { kind: "notFound" };
    const bytes = new Int8Array(Math.ceil(known * 187.5) * 3);
    for (let at = 0; at < bytes.length; at += 3) {
      const top = level(seed, at / 3 / 187.5) * 127;
      const wobble = 0.72 + 0.28 * Math.abs(Math.sin(at * 12.9898));
      [bytes[at], bytes[at + 1], bytes[at + 2]] = [-top * wobble, top * (1.72 - wobble) * 0.98, top * 0.7];
    }
    return bytes.buffer;
  },
  studio_detail: ({ media: id, from, to, count }) => {
    const { seed } = media.get(id)!;
    const pairs = new Int16Array(count * 2);
    for (let at = 0; at < count; at++) {
      const second = from + ((to - from) * at) / count;
      const value = level(seed, second) * Math.sin(second * 1500) * 32000;
      const spread = Math.min(1, (to - from) / count / 0.002) * level(seed, second) * 30000;
      [pairs[at * 2], pairs[at * 2 + 1]] = [Math.max(-32767, value - spread), Math.min(32767, value + spread)];
    }
    return pairs.buffer;
  },
  studio_play: ({ at, to }) => play(to ?? Math.max(0, ...project!.tracks.flatMap((track) => track.clips.map((clip) => clip.start + clip.length))), at),
  studio_tool: async ({ media: id, from, to, tool }) => {
    if (tool.type === "karaoke") await studioDjTable(emit, make).studio_split!({ media: media.get(id)! });
    return make(media.get(id)!.name, to - from);
  },
  studio_make: ({ seconds }) => make("", seconds),
  studio_silences: ({ from }) => [[from + 1, from + 1.6], [from + 3, from + 3.5]],
  studio_loudness: () => ({ loudness: -20, peak: 0.5 }),
  studio_beats: async ({ media: id }) => {
    await new Promise((done) => setTimeout(done, 500));
    const { duration, seed } = media.get(id)!;
    const bpm = 96 + ((seed * 13) % 60);
    return { bpm, beats: Array.from({ length: Math.floor((duration * bpm) / 60) - 1 }, (_, at) => 0.21 + (at * 60) / bpm), downbeat: 1, key: { tonic: Math.round(seed) % 12, minor: made % 2 === 0 }, confidence: 0.9 };
  },
  studio_clipboard: () => ({ own: true, files: ["x"] }),
  studio_save: ({ sound }) => ({ id: sound ?? "s1", title: project!.name }),
  studio_share: () => "x.mp3",
});
