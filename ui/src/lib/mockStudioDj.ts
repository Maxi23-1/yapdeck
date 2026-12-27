// Mixes, drops and songs taken apart in the stand-in for the Rust side: roughly the right shape, and
// nobody can hear that the beats are made up.

import type { Clip, Commands, Events, Media, MixStyle, Project, Track } from "./api";

type Emit = <K extends keyof Events>(event: K, payload: Events[K]) => void;
type Make = (name: string, duration: number, more?: Partial<Media>) => Media;

const pause = (time: number) => new Promise((done) => setTimeout(done, time));
const BEAT = 0.5;
let count = 0;

function clipOf(media: Media, start: number, more: Partial<Clip> = {}): Clip {
  return {
    id: `dj${++count}`, name: media.name, media: media.id, start, length: media.duration, from: 0, speed: 1, pitch: 0, reverse: false,
    gain: 1, fadeIn: 0, fadeOut: 0, points: [], sweep: [], bass: [], effects: [], ...more,
  };
}

const end = (clip: Clip) => clip.start + clip.length;

/** On the track of the effects, which is made if there is none. */
function withSounds(project: Project, name: string, clips: Clip[], media: Media[]): Project {
  const known = project.tracks.find((track) => track.name === name);
  const track: Track = known ?? { id: `dj${++count}`, name, color: 2, volume: 1, pan: 0, muted: false, solo: false, effects: [], clips: [] };
  const next = { ...track, clips: [...track.clips, ...clips] };
  return { ...project, media: [...project.media, ...media], tracks: known ? project.tracks.map((other) => (other === known ? next : other)) : [...project.tracks, next] };
}

const mapClips = (project: Project, change: (clip: Clip) => Clip): Project => ({ ...project, tracks: project.tracks.map((track) => ({ ...track, clips: track.clips.map(change) })) });

export const studioDjTable = (emit: Emit, make: Make): { [K in keyof Commands]?: (args: Commands[K][0]) => unknown } => ({
  studio_mix: async ({ project, row, joins, names }) => {
    await pause(700);
    const made: Commands["studio_mix"][1]["joins"] = [];
    for (const [at, join] of joins.entries()) {
      const all = project.tracks.flatMap((track) => track.clips);
      const [first, second] = [all.find((clip) => clip.id === row[at])!, all.find((clip) => clip.id === row[at + 1])!];
      const style: MixStyle = join.style ?? (["smooth", "filter", "bass"] as const)[at % 3];
      if (style === "singer" && !project.media.find((media) => media.id === first.media)?.part) throw { kind: "needsParts" };
      const beats = join.beats ?? { smooth: 32, singer: 32, epic: 32, bass: 16, filter: 16, riser: 16, echo: 8, wash: 8, tape: 4, cut: 4 }[style];
      const length = beats * BEAT;
      const from = end(first) - length;
      const by = from - second.start;
      const [out, into] = [first.length - length, 0];
      project = mapClips(project, (clip) => {
        if (clip.id === first.id) return { ...clip, fadeOut: 0, points: [[out, 1], [out + length * 0.6, 0.8], [clip.length, 0]], sweep: [[out, 0], [clip.length, 0.5]], bass: [[out + length / 2 - 0.1, 1], [out + length / 2, 0]] };
        if (clip.id === second.id) return { ...clip, fadeIn: 0, start: clip.start + by, points: [[into, 0], [length * 0.4, 0.9], [length, 1]], bass: [[length / 2 - 0.1, 0], [length / 2, 1]] };
        return clip.start >= second.start ? { ...clip, start: clip.start + by } : clip;
      });
      // Not on top of each other.
      const home = project.tracks.findIndex((track) => track.clips.some((clip) => clip.id === second.id));
      const clash = project.tracks[home].clips.some((clip) => clip.id === first.id);
      if (clash) {
        const moved = project.tracks[home].clips.find((clip) => clip.id === second.id)!;
        const tracks = project.tracks.map((track, index) => (index === home ? { ...track, clips: track.clips.filter((clip) => clip !== moved) } : track));
        const other = tracks.findIndex((track, index) => index !== home && track.id.startsWith("mix"));
        if (other >= 0) tracks[other] = { ...tracks[other], clips: [...tracks[other].clips, moved] };
        else tracks.splice(home + 1, 0, { ...tracks[home], id: `mix${++count}`, color: 9, clips: [moved] });
        project = { ...project, tracks };
      }
      if (style === "riser" || style === "epic") {
        const [riser, impact] = [make(names.riser, length, { id: `fx-riser-${++count}` }), make(names.impact, 3, { id: `fx-impact-${count}` })];
        project = withSounds(project, names.effects, [clipOf(riser, from), clipOf(impact, from + length)], [riser, impact]);
      }
      made.push({
        clips: [first.id, second.id], style, beats, best: join.best ?? style === "epic", back: join.back ?? at % 2 === 0, from, to: from + length,
        tempo: at % 2 ? 1 : 0.968, level: at ? 0 : -2.4, notes: [],
      });
    }
    return { project, joins: made };
  },
  studio_drop: async ({ project, wish, names }) => {
    await pause(600);
    const bar = BEAT * 4;
    const at = Math.round(wish.at / bar) * bar;
    const from = Math.max(0, at - wish.beats * BEAT);
    const [riser, roll, impact] = [["riser", at - from - 0.5], ["roll", at - from - 0.5], ["impact", 3.2]].map(([key, seconds]) => make(names[key], seconds as number, { id: `fx-${key}-${++count}` }));
    const quiet = mapClips(project, (clip) =>
      clip.start < at - 1 && end(clip) > at + 1 ? { ...clip, points: [[from - clip.start, 1], [at - 0.52 - clip.start, 0.75], [at - 0.5 - clip.start, 0], [at - 0.02 - clip.start, 0], [at - clip.start, 1]] } : clip,
    );
    return {
      project: withSounds(quiet, names.effects, [clipOf(riser, from), clipOf(impact, at)], [riser, roll, impact]),
      from, at, until: at + 8, beats: wish.beats, jumped: wish.jump, notes: [],
    };
  },
  studio_moments: async () => {
    await pause(500);
    return [32, 64, 118, 160].map((at) => ({ at, clip: "", score: 1 }));
  },
  studio_guests: ({ media }) => media.map((item) => `guest-${item.id}`),
  studio_split: async ({ media }) => {
    const id = `guest-${media.id}`;
    for (let at = 0; at <= 1; at += 0.05) {
      emit("djSplit", { id, progress: at });
      await pause(120);
    }
    emit("djSplit", { id, progress: null });
    return [0, 1, 2, 3].map((part) => ({ media: make(media.name, media.duration, { id: `${media.id}-part${part}`, part: { song: media.id, part } }), gain: 1 }));
  },
  studio_take_mashup: async ({ names }) => {
    await pause(500);
    const parts = names.parts.slice(0, 4).map((name, at) => make(name, 90, { id: `mash-${++count}-${at}` }));
    return {
      id: `mashup${++count}`, name: names.title, sound: null, volume: 1, effects: [], tempo: { bpm: 120, start: 0 }, media: parts,
      tracks: parts.map((media, at) => ({ id: `dj${++count}`, name: names.parts[at], color: at * 2, volume: 1, pan: 0, muted: false, solo: false, effects: [], clips: [clipOf(media, at * 4, { length: 80 - at * 4 })] })),
    } satisfies Project;
  },
});
