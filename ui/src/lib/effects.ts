import type { ClipEdit, EffectConfig, EffectSpec } from "./api";

/** Presets leave out what is usual. */
export const complete = (effects: Partial<EffectConfig>[] = []): EffectConfig[] =>
  effects.map((effect) => ({ kind: effect.kind!, enabled: effect.enabled ?? true, params: { ...effect.params } }));

/** The effects of a preset for files, for where nothing can be faster or backwards from the end. */
export const chainOf = (edit: Partial<ClipEdit>): EffectConfig[] => [
  ...(edit.pitch ? [{ kind: "pitch", enabled: true, params: { pitch: edit.pitch, formant: Math.min(12, Math.max(-12, edit.pitch)) } }] : []),
  ...(edit.reverse ? [{ kind: "backwards", enabled: true, params: { chunk: 420, mix: 100 } }] : []),
  ...complete(edit.effects),
];

/** With a value for everything that can be set. */
export const filled = (chain: EffectConfig[], specs: Map<string, EffectSpec>): EffectConfig[] =>
  chain.map((effect) => ({
    ...effect,
    params: { ...Object.fromEntries(specs.get(effect.kind)?.params.map((param) => [param.id, param.default]) ?? []), ...effect.params },
  }));

/** Whether two filled chains sound the same. Numbers lose a little on their way through the engine. */
export const sameChain = (a: EffectConfig[], b: EffectConfig[]) =>
  a.length === b.length &&
  a.every((effect, at) => {
    const other = b[at];
    const ids = Object.keys(effect.params);
    return (
      effect.kind === other.kind &&
      effect.enabled === other.enabled &&
      ids.length === Object.keys(other.params).length &&
      ids.every((id) => Math.abs(effect.params[id] - (other.params[id] ?? NaN)) < 1e-3)
    );
  });
