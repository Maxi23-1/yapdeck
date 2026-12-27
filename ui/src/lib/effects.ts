import type { ClipEdit, EffectConfig } from "./api";

/** Presets leave out what is usual. */
export const complete = (effects: Partial<EffectConfig>[] = []): EffectConfig[] =>
  effects.map((effect) => ({ kind: effect.kind!, enabled: effect.enabled ?? true, params: { ...effect.params } }));

/** The effects of a preset for files, for where nothing can be faster or backwards from the end. */
export const chainOf = (edit: Partial<ClipEdit>): EffectConfig[] => [
  ...(edit.pitch ? [{ kind: "pitch", enabled: true, params: { pitch: edit.pitch, formant: Math.min(12, Math.max(-12, edit.pitch)) } }] : []),
  ...(edit.reverse ? [{ kind: "backwards", enabled: true, params: { chunk: 420, mix: 100 } }] : []),
  ...complete(edit.effects),
];
