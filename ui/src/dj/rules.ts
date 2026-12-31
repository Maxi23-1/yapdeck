// Which deck is heard, which one comes next, and what goes together.

import { PALETTE } from "../lib/palette";
import type { DeckState, DjSong, DjState, Side, SongKey } from "./api";

export const LETTERS = ["A", "B", "C", "D"] as const;
export const ALL: readonly Side[] = [0, 1, 2, 3];

/** B and D are on the right of the crossfader. */
export const isRight = (side: Side) => side % 2 === 1;

/** How much the crossfader lets through, 0 to 1. */
export const share = (side: Side, fader: number) => (isRight(side) ? Math.sin((fader * Math.PI) / 2) : Math.cos((fader * Math.PI) / 2));

type Table = Pick<DjState, "decks" | "fader" | "count">;
const used = ({ count }: Table) => ALL.slice(0, count);

/** The deck that everybody hears most. */
export function front(table: Table): Side {
  const { decks, fader } = table;
  const heard = (side: Side) => {
    const deck = decks[side];
    return (deck.playing ? 100 : deck.track ? 10 : 0) + share(side, fader) * Math.min(1, deck.volume);
  };
  return used(table).reduce((best, side) => (heard(side) > heard(best) + 1e-6 ? side : best), 0 as Side);
}

/** The deck for the next song: one that is empty or silent. Null if all of them play. */
export function freeSide(table: Table): Side | null {
  const { decks } = table;
  const now = front(table);
  const rank = (side: Side) => (decks[side].playing ? 99 : (decks[side].track ? 10 : 0) + (side === now ? 5 : 0) + (isRight(side) === isRight(now) && decks[now].playing ? 2 : 0));
  const best = used(table).reduce((best, side) => (rank(side) < rank(best) ? side : best), 0 as Side);
  return decks[best].playing ? null : best;
}

export const waiting = (table: Table): Side[] => used(table).filter((side) => side !== front(table) && table.decks[side].track);

/** Where the button goes: the deck that was chosen, or the one that waits and fits best. */
export function nextDeck(table: Table, chosen: Side | null, songs: (DjSong | undefined)[]): Side | null {
  const others = waiting(table);
  if (chosen !== null && others.includes(chosen)) return chosen;
  const now = front(table);
  const RANK = { great: 0, good: 1, far: 2 };
  const rank = (side: Side) => {
    const song = songs[side];
    const fit = song && match(song, songs[now], table.decks[now]);
    return (table.decks[side].playing ? 20 : 0) + (isRight(side) === isRight(now) ? 1.5 : 0) + (fit ? RANK[fit] : 1);
  };
  return others.length ? others.reduce((best, side) => (rank(side) < rank(best) ? side : best)) : null;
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
