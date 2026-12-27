// The kinds of mashup, each with a creature that stands for it.

import type { Look } from "../lib/api";
import { PALETTE } from "../lib/palette";
import type { Preset } from "./api";

export const CHARACTERS: Record<Preset, { color: string; look: Look }> = {
  auto: { color: PALETTE[9], look: { body: "blob", eyes: "star", mouth: "smile", top: "antenna" } },
  vocal: { color: PALETTE[6], look: { body: "drop", eyes: "big", mouth: "open", top: "none" } },
  duel: { color: PALETTE[0], look: { body: "square", eyes: "three", mouth: "fangs", top: "horns" } },
  party: { color: PALETTE[2], look: { body: "round", eyes: "wink", mouth: "open", top: "mohawk" } },
  festival: { color: PALETTE[8], look: { body: "hex", eyes: "visor", mouth: "smile", top: "bolt" } },
  chill: { color: PALETTE[5], look: { body: "cloud", eyes: "sleepy", mouth: "small", top: "none" } },
  medley: { color: PALETTE[4], look: { body: "wide", eyes: "dots", mouth: "smile", top: "ears" } },
  short: { color: PALETTE[1], look: { body: "bean", eyes: "cyclops", mouth: "open", top: "bolt" } },
};

/** One for each place in the list of songs. */
export const SINGERS: Look[] = [
  { body: "round", eyes: "big", mouth: "open", top: "ears" },
  { body: "bean", eyes: "star", mouth: "smile", top: "antenna" },
  { body: "square", eyes: "wink", mouth: "open", top: "mohawk" },
  { body: "drop", eyes: "dots", mouth: "smile", top: "horns" },
];
