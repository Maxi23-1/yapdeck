// How the ways from one song to the next look and what they are called.

import type { IconName } from "../../components/Icon.svelte";
import type { DropKind } from "../../dj/api";
import type { MixStyle } from "../../lib/api";
import { t, type Key } from "../../lib/i18n.svelte";
import { PALETTE } from "../../lib/palette";
import type { Tool } from "./dj.svelte";

export const TOOLS: { id: Tool; icon: IconName; color: string }[] = [
  { id: "mix", icon: "cross", color: PALETTE[6] },
  { id: "drop", icon: "rise", color: PALETTE[2] },
  { id: "mashup", icon: "weave", color: PALETTE[9] },
  { id: "split", icon: "tracks", color: PALETTE[4] },
];

export const MIX_LOOKS: Record<MixStyle, { icon: IconName; color: string }> = {
  smooth: { icon: "cross", color: PALETTE[6] },
  bass: { icon: "turns", color: PALETTE[7] },
  filter: { icon: "sliders", color: PALETTE[5] },
  singer: { icon: "face", color: PALETTE[9] },
  echo: { icon: "echo", color: PALETTE[8] },
  wash: { icon: "waves", color: PALETTE[4] },
  riser: { icon: "rise", color: PALETTE[2] },
  epic: { icon: "rocket", color: PALETTE[0] },
  tape: { icon: "tape", color: PALETTE[1] },
  cut: { icon: "scissors", color: PALETTE[3] },
};

export const styleName = (style: MixStyle) => t(style === "bass" ? "studio.dj.bass" : `dj.style.${style}`);
export const dropName = (kind: DropKind) => t(`dj.dropKind.${kind}` as Key);
