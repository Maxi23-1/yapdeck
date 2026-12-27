// The songs on the timeline, and where one meets the next. A song can be several clips: its parts,
// and the pieces it was cut into. `crates/studio/src/dj/tune.rs` sees them the same way.

import type { Clip, Id, Media, Project, Track } from "../../lib/api";
import { endOf, newId, whole } from "../edit";

/** Shorter ones are sounds, in seconds. */
const LEAST = 12;
/** Further apart they do not meet, in seconds. */
const APART = 4;
/** What recordings are called that were made for mixes and drops, or are the tracks of a mashup. */
const MADE = /^(fx-|mash-)/;
/** A stretch in which a song goes back to its own tempo. */
const GLIDE = /^glide-/;

export interface Song {
  ids: Id[];
  /** Its first and its last piece. */
  first: Clip;
  last: Clip;
  start: number;
  end: number;
  /** Rows of its first piece from the top. */
  row: number;
  hasParts: boolean;
  /** The recording that it is, or is a part of. */
  media: Id;
}

const originOf = (clip: Clip) => (clip.reverse ? endOf(clip) + clip.from / clip.speed : clip.start - clip.from / clip.speed);

export const isMade = (clip: Clip) => MADE.test(clip.media);

/** Every song that is long enough to be mixed, from left to right. */
export function songsOn(project: Project, least = LEAST): Song[] {
  const media = new Map(project.media.map((item) => [item.id, item]));
  const partOf = (clip: Clip) => media.get(clip.media)?.part;
  const all = project.tracks.flatMap((track, row) => track.clips.filter((clip) => !isMade(clip)).map((clip) => ({ clip, row }))).sort((a, b) => a.clip.start - b.clip.start || a.row - b.row);
  const songs: Song[] = [];
  /** Those that can still go on, so that hundreds of short pieces do not slow anything down. */
  let going: Song[] = [];
  for (const { clip, row } of all) {
    going = going.filter((song) => song.end > clip.start - 0.05);
    const part = partOf(clip);
    const id = part?.song ?? clip.media;
    const goesOn = ({ last, end, media }: Song) => {
      if (clip.start > end + 0.02) return false;
      // The way back to its own tempo is a recording of its own, and after it the song has another speed.
      if (GLIDE.test(clip.media) || GLIDE.test(last.media)) return clip.name === last.name && clip.start > last.start + 1 && clip.start > end - 0.05;
      return media === id && clip.speed === last.speed && clip.reverse === last.reverse && Math.abs(originOf(clip) - originOf(last)) < 0.002;
    };
    const song = going.find(goesOn);
    if (!song) {
      const fresh = { ids: [clip.id], first: clip, last: clip, start: clip.start, end: endOf(clip), row, hasParts: !!part, media: id };
      songs.push(fresh);
      going.push(fresh);
      continue;
    }
    song.ids.push(clip.id);
    song.row = Math.min(song.row, row);
    if (!GLIDE.test(clip.media)) song.media = id;
    if (endOf(clip) > song.end) [song.last, song.end] = [clip, endOf(clip)];
  }
  return songs.filter((song) => song.end - song.start >= least);
}

export type Meeting = [Song, Song];

/** Where one song ends and the next begins, whether they touch, overlap or have a little silence between them. */
export function meetings(songs: Song[]): Meeting[] {
  return songs.flatMap((song): Meeting[] => {
    const next = songs.find((other) => other.start > song.start + (song.end - song.start) * 0.4 && other.start <= song.end + APART && other.end > song.end);
    return next ? [[song, next]] : [];
  });
}

/** Whether one song leaves while the other comes in already. */
export const isMixed = ([first, second]: Meeting) => first.end - second.start > 1 && first.last.points.length > 0;

/** Songs that follow each other without a gap, as long as it goes. */
export function rows(met: Meeting[]): Song[][] {
  const result: Song[][] = [];
  for (const [first, second] of met) {
    const row = result.find((row) => row.at(-1) === first);
    if (row) row.push(second);
    else result.push([first, second]);
  }
  return result;
}

/** The parts of a song take the place of some clips of it, each on a track of its own. */
export function takeApart(project: Project, clips: Set<Id>, parts: { media: Media; gain: number }[], names: string[], color: (used: number[]) => number): { project: Project; ids: Set<Id> } {
  const ids = new Set<Id>();
  const used = project.tracks.map((track) => track.color);
  const fresh = () => {
    used.push(color(used));
    return used.at(-1)!;
  };
  const tracks = project.tracks.flatMap((track): Track[] => {
    const chosen = track.clips.filter((clip) => clips.has(clip.id));
    if (!chosen.length || !parts.length) return [track];
    const rest = track.clips.filter((clip) => !clips.has(clip.id));
    const made = parts.map(({ media, gain }, index): Track => {
      // Alone on its track, the first part stays there.
      const stays = !index && !rest.length;
      const pieces = chosen.map((clip) => ({ ...clip, id: newId(), media: media.id, gain: clip.gain * gain }));
      pieces.forEach((clip) => ids.add(clip.id));
      return { ...track, id: stays ? track.id : newId(), color: stays ? track.color : fresh(), name: names[media.part!.part], clips: pieces };
    });
    return rest.length ? [{ ...track, clips: rest }, ...made] : made;
  });
  return { project: { ...project, tracks, media: known(project.media, parts.map((part) => part.media)) }, ids };
}

/** Recordings of both lists, each once. */
export const known = (media: Media[], more: Media[]) => [...media, ...more.filter((item) => !media.some((other) => other.id === item.id))];

/** Lays the tracks of another project next to those that are there, from a moment on. */
export function bringIn(project: Project, other: Project, at: number): { project: Project; ids: Set<Id> } {
  const ids = new Set<Id>();
  const tracks = other.tracks.map((track) => {
    const clips = track.clips.map((clip) => ({ ...clip, id: newId(), start: whole(clip.start + at) }));
    clips.forEach((clip) => ids.add(clip.id));
    return { ...track, id: newId(), volume: track.volume * other.volume, effects: [...track.effects, ...other.effects], clips };
  });
  const used = project.tracks.some((track) => track.clips.length) ? project.tracks : [];
  return { project: { ...project, tempo: used.length ? project.tempo : other.tempo, tracks: [...used, ...tracks], media: known(project.media, other.media) }, ids };
}
