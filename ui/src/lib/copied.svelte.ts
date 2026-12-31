// Effects that were copied, to be put on something else. They stay until others are copied.

import type { ClipEdit, EffectConfig } from "./api";
import { t } from "./i18n.svelte";
import { toast } from "./state.svelte";

/** What an effect is made of. How long something is or where it fades is not a part of it. */
export type Sounding = Pick<ClipEdit, "speed" | "pitch" | "reverse" | "effects">;
export interface Copied extends Sounding {
  /** Just one effect, which joins those that are there already. */
  single: boolean;
}

const KEPT = "effects.copied";
export const PLAIN: Sounding = { speed: 1, pitch: 0, reverse: false, effects: [] };
export const isPlain = ({ speed, pitch, reverse, effects }: Sounding) => speed === 1 && !pitch && !reverse && !effects.length;

function known(): Copied | null {
  try {
    const kept = JSON.parse(localStorage.getItem(KEPT) ?? "null");
    return Array.isArray(kept?.effects) ? { ...PLAIN, single: false, ...kept } : null;
  } catch {
    return null;
  }
}

let held = $state.raw<Copied | null>(known());
export const copied = () => held;

export function copyEffects(sound: Partial<Sounding>, single = false) {
  const { speed, pitch, reverse, effects } = { ...PLAIN, ...sound };
  // A copy, because what it comes from goes on changing.
  held = JSON.parse(JSON.stringify({ speed, pitch, reverse, effects, single })) as Copied;
  localStorage.setItem(KEPT, JSON.stringify(held));
  toast(t("effects.copied"));
}

/** What something sounds like once the copied effects are on it. */
export function pasted(on: Sounding, from: Copied): Sounding {
  const { single, ...sound } = structuredClone(from);
  return single ? { ...on, effects: [...on.effects, ...sound.effects] } : sound;
}

/** The same for what only has a chain. */
export const joined = (chain: EffectConfig[], more: EffectConfig[], single: boolean) => (single ? [...chain, ...more] : more);
