import { expect, test } from "bun:test";
import type { EffectSpec } from "../src/lib/api";
import { filled, sameChain } from "../src/lib/effects";
import { effectsOf, NEUTRAL } from "../src/lib/quick";

const specs = new Map([["tempo", { params: [{ id: "speed", default: 0.7 }, { id: "mix", default: 100 }] } as unknown as EffectSpec]]);

test("a chain is still the same after a trip through the engine", () => {
  const chain = filled([{ kind: "tempo", enabled: true, params: { speed: 1.4 } }], specs);
  expect(chain[0].params).toEqual({ speed: 1.4, mix: 100 });
  expect(sameChain(chain, [{ ...chain[0], params: { mix: 100, speed: 1.399999976 } }])).toBe(true);
  expect(sameChain(chain, [{ ...chain[0], params: { mix: 100, speed: 1.35 } }])).toBe(false);
  expect(sameChain(chain, [{ ...chain[0], enabled: false }])).toBe(false);
});

test("only the controls that do something end up in a voice", () => {
  expect(effectsOf(NEUTRAL)).toEqual([]);
  expect(effectsOf({ ...NEUTRAL, size: 100, echo: 50 })).toEqual([
    { kind: "pitch", enabled: true, params: { pitch: 0, formant: -9 } },
    { kind: "echo", enabled: true, params: { time: 280, feedback: 47.5, mix: 36 } },
  ]);
});
