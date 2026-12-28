// What a voice is called, and what a new one starts with.
import type { Voice } from "./api";
import { maybe, t } from "./i18n.svelte";
import { PALETTE } from "./palette";
import { app } from "./state.svelte";

export const nameOf = (voice: Voice) => (voice.custom ? voice.name : maybe(`voice.${voice.id}`, voice.name));

const EMPTY: Omit<Voice, "color" | "look"> = {
  id: "",
  name: "",
  category: "Mine",
  about: "",
  chain: [],
  custom: true,
  changed: false,
  favorite: false,
  hotkey: null,
};
const PARTS = {
  body: ["blob", "round", "square", "tall", "wide", "spiky", "ghost", "bot", "drop", "cloud", "bean", "hex"],
  eyes: ["dot", "big", "sleepy", "angry", "cyclops", "visor", "wink", "spiral", "star", "cross", "three", "tired"],
  mouth: ["smile", "fangs", "flat", "zigzag", "open", "grill", "tongue", "beak", "small", "teeth"],
  top: ["none", "horns", "antenna", "halo", "headset", "tophat", "crown", "ears", "mohawk", "leaf", "cap", "bolt"],
};
const any = <T,>(list: readonly T[]): T => list[Math.floor(Math.random() * list.length)];

export const face = () => ({
  look: { body: any(PARTS.body), eyes: any(PARTS.eyes), mouth: any(PARTS.mouth), top: any(PARTS.top) },
  color: any(PALETTE),
});

export const blankVoice = (name = t("lab.untitled")): Voice => ({ ...EMPTY, ...face(), name });

/** What makes a new voice of one that may exist, with a name of its own. */
export function asCopy(voice: Voice): Partial<Voice> {
  const original = app.voices.find((item) => item.id === voice.id);
  const renamed = !original || voice.name !== original.name;
  return { id: "", custom: true, changed: false, hotkey: null, name: renamed ? voice.name : t("lab.copyOf", { name: nameOf(original) }) };
}
