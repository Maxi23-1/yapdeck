// The DJ in the menu of what is chosen on the timeline.

import { DROPS } from "../../dj/api";
import { DROP_ICONS } from "../../dj/choices";
import { MIXES } from "../../lib/api";
import { t } from "../../lib/i18n.svelte";
import type { MenuItem } from "../../lib/menu.svelte";
import { studio } from "../studio.svelte";
import { dj } from "./dj.svelte";
import { MIX_LOOKS, dropName, styleName } from "./looks";
import { mash } from "./mash.svelte";
import type { Meeting, Song } from "./songs";

export function mixItems(meeting: Meeting): MenuItem[] {
  const mix = (style: (typeof MIXES)[number] | null) => () => {
    dj.show("mix");
    dj.mix(meeting, style);
  };
  return [
    { label: t("studio.dj.surprise"), icon: "wand", run: mix(null) },
    ...MIXES.map((style, at) => ({ label: styleName(style), icon: MIX_LOOKS[style].icon, divided: at === 0, run: mix(style) })),
  ];
}

export function djMenu(): MenuItem[] {
  const { clips } = studio;
  const isChosen = (song: Song) => song.ids.some((id) => clips.has(id));
  const songs = dj.songs.filter(isChosen);
  if (!songs.length) return [];
  // Two neighbours that are both chosen come first, and otherwise the way out of the chosen one.
  const met = dj.meetings.filter(([first, second]) => isChosen(first) && isChosen(second));
  const meeting = met[0] ?? dj.meetings.find(([first]) => isChosen(first)) ?? dj.meetings.find(([, second]) => isChosen(second));
  const row = met.length > 1 ? dj.rows.find((row) => row.includes(met[0][0]))?.filter(isChosen) : null;
  const at = studio.cursor;
  const isUnder = songs.some((song) => at > song.start && at < song.end);
  const whole = songs.filter((song) => !song.hasParts);
  const items: MenuItem[] = [];
  if (row) items.push({ label: t("studio.dj.mixAll_other", { count: String(row.length) }), icon: "cross", run: () => (dj.show("mix"), dj.mixAll(row)) });
  else if (meeting) items.push({ label: t("studio.dj.mixInto", { title: dj.title(isChosen(meeting[0]) ? meeting[1] : meeting[0]) }), icon: "cross", items: () => mixItems(meeting) });
  if (isUnder) {
    items.push({
      label: t("studio.dj.dropHere"),
      icon: "rise",
      items: DROPS.map((kind) => ({ label: dropName(kind), icon: DROP_ICONS[kind], run: () => (dj.show("drop"), dj.dropAt(at, kind)) })),
    });
  }
  if (songs.length > 1) items.push({ label: t("studio.dj.makeMashup"), icon: "weave", run: () => (mash.choose(clips), dj.show("mashup")) });
  if (whole.length) items.push({ label: t("dj.splitShort"), icon: "tracks", run: () => (dj.show("split"), dj.split(whole)) });
  // The menu is long enough as it is.
  const shown = items.length > 2 ? [items[0], { label: t("studio.dj"), icon: "dj" as const, items: items.slice(1) }] : items;
  return shown.map((item, index) => ({ ...item, divided: index === 0 }));
}
