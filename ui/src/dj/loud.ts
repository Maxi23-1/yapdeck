// Volumes of songs and of their parts. They go up to 500%, and the first half of a slider is what goes up to 100%.

import { fromBoost, toBoost } from "../components/Slider.svelte";
import { PARTS, type Side } from "./api";
import { act, decks } from "./decks.svelte";

/** As much as the engine takes. */
export const LOUDEST = 5;
const SILENT = 0.02;

/** Where a volume is on its slider, 0 to 1. */
export const placeOf = (volume: number) => toBoost(volume, LOUDEST);
export const isOn = (volume: number) => volume > SILENT;

/** What a range input needs to set a volume. It is drawn to 100%, unless the keyboard moves it. */
export function slides(send: (volume: number) => void) {
  let pointing = false;
  return {
    type: "range",
    min: 0,
    max: 1,
    step: 0.005,
    onpointerdown: () => void (pointing = true),
    onkeydown: () => void (pointing = false),
    oninput: (event: Event) => {
      const input = event.currentTarget as HTMLInputElement;
      const volume = fromBoost(input.valueAsNumber, LOUDEST, pointing);
      if (volume === 1) input.value = "0.5";
      send(volume);
    },
    ondblclick: () => send(1),
  } as const;
}

export const setPart = (side: Side, part: number, value: number) => act({ do: "part", deck: side, part, value });

/** What a part goes back to after being silent. */
const before = new Map<string, number>();

/** Takes a part out, or brings it back as loud as it was. */
export function togglePart(side: Side, part: number) {
  const now = decks.state.decks[side].parts[part];
  const key = `${side}.${part}`;
  if (isOn(now)) before.set(key, now);
  setPart(side, part, isOn(now) ? 0 : (before.get(key) ?? 1));
}

/** Only this part, and the second time all of them again. */
export function soloPart(side: Side, part: number) {
  const { parts } = decks.state.decks[side];
  const isAlone = parts.every((volume, at) => isOn(volume) === (at === part));
  PARTS.forEach((_, at) => {
    if (at === part ? !isOn(parts[at]) : isOn(parts[at]) !== isAlone) togglePart(side, at);
  });
}
