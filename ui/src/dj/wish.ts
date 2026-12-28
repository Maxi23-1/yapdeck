// What a mashup can be asked for, on the DJ page and in the sound editor alike.

import { t } from "../lib/i18n.svelte";
import { PARTS, type DjSong, type MashupNames, type Wish } from "./api";

export const MOST = 4;

export type Choices = Omit<Wish, "seed" | "preset">;
/** Everything as the preset says. */
export const untouched = (): Choices => ({
  chaos: null, voices: null, weave: null, lead: null, beat: null, muted: [], seconds: null, energy: null, tempo: null, drops: null, dropKind: null, effects: null,
});

export const newSeed = () => Math.floor(Math.random() * 2 ** 31);

/** Songs are places in the list, so choices about one of them move with it, or go with it. */
export function without(choices: Choices, gone: number): Choices {
  const moved = (place: number | null) => (place === null || place === gone ? null : place > gone ? place - 1 : place);
  return { ...choices, lead: moved(choices.lead), beat: moved(choices.beat), muted: choices.muted.filter((place) => place !== gone).map((place) => moved(place)!) };
}

/** The beginning of the first name and the end of the last. */
export function silly(songs: Pick<DjSong, "title">[]): string {
  const words = (title: string) => title.replace(/[([].*?[)\]]| \| .*/g, "").split(/\s+/).filter(Boolean);
  const [first, last] = [words(songs[0]?.title ?? ""), words(songs.at(-1)?.title ?? "")];
  const half = first.slice(0, Math.max(1, Math.ceil(first.length / 2)));
  return [...half, ...last.slice(Math.min(last.length - 1, Math.floor(last.length / 2)))].join(" ");
}

const KINDS = ["intro", "tease", "verse", "chorus", "build", "drop", "break", "duel", "switch", "final", "outro"] as const;

/** What the tracks and pieces of a mashup are called in the sound editor. */
export const namesOf = (title: string): MashupNames => ({
  title,
  parts: [...PARTS.map((part) => t(`dj.stem.${part}`)), t("dj.wholeSong"), t("dj.effects")],
  kinds: Object.fromEntries(KINDS.map((kind) => [kind, t(`dj.mash.part.${kind}`)])),
});
