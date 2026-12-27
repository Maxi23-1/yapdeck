// The controls above the voices, which change your voice whatever voice is on.
import type { Quick } from "./api";

export const NEUTRAL: Quick = { pitch: 0, speed: 1, size: 0, echo: 0, reverse: false, invert: false, stutter: false, dizzy: false };

export const controls = Object.keys(NEUTRAL) as (keyof Quick)[];

export const isChanged = (quick: Quick, control: keyof Quick) => quick[control] !== NEUTRAL[control];

export const isNeutral = (quick: Quick) => !controls.some((control) => isChanged(quick, control));

/** Bends the creature of a voice the way the controls bend the voice. Empty if they do not. */
export function pose(quick: Quick): string {
  if (isNeutral(quick)) return "";
  const size = 1 + (quick.size > 0 ? 0.12 : 0.4) * (quick.size / 100);
  const stretch = quick.pitch / 100;
  const across = size * (1 - stretch) * (quick.reverse ? -1 : 1);
  const up = size * (1 + stretch) * (quick.invert ? -1 : 1);
  return `rotate(${quick.dizzy ? 14 : 0}deg) scale(${across.toFixed(3)}, ${up.toFixed(3)})`;
}
