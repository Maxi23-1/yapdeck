// The controls above the voices, which change your voice whatever voice is on.
import type { EffectConfig, Quick } from "./api";

export const NEUTRAL: Quick = { pitch: 0, speed: 1, size: 0, echo: 0, reverse: false, invert: false, stutter: false, dizzy: false };

export const controls = Object.keys(NEUTRAL) as (keyof Quick)[];

export const isChanged = (quick: Quick, control: keyof Quick) => quick[control] !== NEUTRAL[control];

export const isNeutral = (quick: Quick) => !controls.some((control) => isChanged(quick, control));

/** The effects behind the controls that do something, to be kept in a voice. The same as in `model/quick.rs`. */
export function effectsOf(quick: Quick): EffectConfig[] {
  const echo = quick.echo / 100;
  const list: [string, boolean, Record<string, number>][] = [
    ["pitch", !!quick.pitch || !!quick.size, { pitch: quick.pitch, formant: (-quick.size / 100) * 9 }],
    ["tempo", quick.speed !== 1, { speed: quick.speed }],
    ["backwards", quick.reverse, { chunk: 420 }],
    ["stutter", quick.stutter, { rate: 2.2, slice: 95, repeats: 3 }],
    ["vibrato", quick.dizzy, { rate: 0.7, depth: 2.4, wander: 100 }],
    ["invert", quick.invert, {}],
    ["echo", quick.echo > 0, { time: 280, feedback: 25 + 45 * echo, mix: 12 + 48 * echo }],
  ];
  return list.filter(([, on]) => on).map(([kind, , params]) => ({ kind, enabled: true, params }));
}

/** Bends the creature of a voice the way the controls bend the voice. Empty if they do not. */
export function pose(quick: Quick): string {
  if (isNeutral(quick)) return "";
  const size = 1 + (quick.size > 0 ? 0.12 : 0.4) * (quick.size / 100);
  const stretch = quick.pitch / 100;
  const across = size * (1 - stretch) * (quick.reverse ? -1 : 1);
  const up = size * (1 + stretch) * (quick.invert ? -1 : 1);
  return `rotate(${quick.dizzy ? 14 : 0}deg) scale(${across.toFixed(3)}, ${up.toFixed(3)})`;
}
