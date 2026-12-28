// The few words shown the first time somebody opens a page. A step points at the element that carries
// its name in `data-tour`, and is left out if there is none.

import type { Look } from "./api";
import type { Key } from "./i18n.svelte";

export interface Step {
  at: string;
  text: Key;
}

export interface Tour {
  /** Place in the palette. */
  color: number;
  /** Who does the talking. */
  look: Look;
  /** Three at most, a sentence each. */
  steps: Step[];
}

export const TOURS: Partial<Record<string, Tour>> = {
  voices: {
    color: 8,
    look: { body: "ghost", eyes: "big", mouth: "smile", top: "none" },
    steps: [
      { at: "voices.pick", text: "tour.voicesPick" },
      { at: "voices.hear", text: "tour.voicesHear" },
      { at: "voices.tune", text: "tour.voicesTune" },
    ],
  },
  mixer: {
    color: 4,
    look: { body: "bot", eyes: "dot", mouth: "open", top: "leaf" },
    steps: [
      { at: "mixer.own", text: "tour.mixerOwn" },
      { at: "mixer.apps", text: "tour.mixerApps" },
    ],
  },
  discover: {
    color: 2,
    look: { body: "blob", eyes: "star", mouth: "teeth", top: "crown" },
    steps: [
      { at: "discover.find", text: "tour.discoverFind" },
      { at: "discover.places", text: "tour.discoverPlaces" },
      { at: "discover.add", text: "tour.discoverAdd" },
    ],
  },
  dj: {
    color: 1,
    look: { body: "round", eyes: "visor", mouth: "smile", top: "antenna" },
    steps: [
      { at: "dj.songs", text: "tour.djSongs" },
      { at: "dj.mix", text: "tour.djMix" },
      { at: "dj.drop", text: "tour.djDrop" },
    ],
  },
  decks: {
    color: 7,
    look: { body: "bot", eyes: "star", mouth: "open", top: "horns" },
    steps: [
      { at: "decks.count", text: "tour.decksCount" },
      { at: "decks.weave", text: "tour.decksWeave" },
      { at: "decks.drawers", text: "tour.decksDrawers" },
    ],
  },
  mashup: {
    color: 9,
    look: { body: "blob", eyes: "wink", mouth: "teeth", top: "ears" },
    steps: [
      { at: "mashup.songs", text: "tour.mashupSongs" },
      { at: "mashup.presets", text: "tour.mashupPresets" },
    ],
  },
};
