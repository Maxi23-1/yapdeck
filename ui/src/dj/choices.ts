// How things look that can be chosen: ways from one song to the next, and drops.

import type { IconName } from "../components/Icon.svelte";
import { PALETTE } from "../lib/palette";
import { STYLES, type DropKind, type Style } from "./api";

/** The big ones, each with a colour of its own. */
export const EPIC: Partial<Record<Style, string>> = {
  epic: PALETTE[0], doubledrop: PALETTE[2], acapella: PALETTE[9], drums: PALETTE[1],
  chop: PALETTE[3], loop: PALETTE[5], wash: PALETTE[6], tape: PALETTE[8],
};
export const CLASSIC = STYLES.filter((style) => !(style in EPIC));

export const STYLE_ICONS: Record<Style, IconName> = {
  epic: "rocket", doubledrop: "twice", acapella: "mic", drums: "drum", chop: "chop", loop: "loop", wash: "waves", tape: "tape",
  smooth: "cross", filter: "sliders", singer: "face", echo: "echo", riser: "rise", brake: "gauge", spin: "spiral", cut: "scissors", fade: "fade",
};

export const DROP_ICONS: Record<DropKind, IconName> = {
  riser: "rise", snare: "drum", stutter: "stutter", vocal: "mic", tape: "tape", double: "twice", filter: "waves", echo: "echo", spin: "spiral", gate: "gate", heart: "heart", siren: "siren",
};
export const DROP_COLORS: Record<DropKind, string> = {
  riser: PALETTE[2], snare: PALETTE[1], stutter: PALETTE[3], vocal: PALETTE[9], tape: PALETTE[8], double: PALETTE[0],
  filter: PALETTE[6], echo: PALETTE[7], spin: PALETTE[5], gate: PALETTE[4], heart: PALETTE[10], siren: PALETTE[11],
};
