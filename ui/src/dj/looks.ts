import type { ClipPreset } from "../lib/api";

/** What people ask for the most. The others follow in their own order. */
const FIRST = ["nightcore", "slowed-reverb", "underwater", "demon", "bass-boosted", "eight-bit", "chipmunk", "next-room", "stadium", "radio", "lo-fi", "vinyl"];

/** Ready-made looks that go with a song that is playing: it cannot run backwards, and it has a tune already. */
export function looksFor(presets: ClipPreset[]): ClipPreset[] {
  const rank = (preset: ClipPreset) => (FIRST.indexOf(preset.id) + 1 || FIRST.length + 1);
  return presets.filter(({ edit }) => !edit.reverse && !edit.effects?.some((effect) => effect.kind === "melody")).sort((a, b) => rank(a) - rank(b));
}
