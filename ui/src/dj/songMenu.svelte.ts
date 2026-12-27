// What can be done with songs of the list: the menu of a right click, and what it opens.

import type { Id } from "../lib/api";
import { call } from "../lib/bridge";
import { t } from "../lib/i18n.svelte";
import type { MenuItem } from "../lib/menu.svelte";
import { app, attempt, openEditor, toast } from "../lib/state.svelte";
import type { DjSong } from "./api";
import { COLORS, decks, enqueue, load, replace } from "./decks.svelte";
import { lose, mash, out, put } from "./maker.svelte";
import { LETTERS } from "./rules";
import { splitSong, stems } from "./split.svelte";

type Dialog = { type: "edit" | "rename"; id: Id } | { type: "delete"; ids: Id[] };
/** The dialog that is open, if any. */
export const dialog = $state<{ open: Dialog | null }>({ open: null });
function ask(what: Dialog) {
  dialog.open = what;
}

const now = (work: Promise<DjSong>) => attempt(work).then((song) => song && replace(song));

/** As a draft, which can be changed before it is added. */
async function toSounds(id: Id) {
  toast(t("dj.preparing"));
  const draft = await attempt(call("dj_draft_song", { id }));
  if (draft) app.sheet = { type: "draft", draft };
}

async function toEditor({ id, place, edit }: DjSong) {
  if (place.type === "sound" && !edit && app.byId.has(place.id)) return openEditor(place.id);
  toast(t("dj.preparing"));
  const draft = await attempt(call("dj_draft_song", { id }));
  const sound = draft && (await attempt(call("add_draft", { id: draft.id, options: { title: draft.title, collections: [], emoji: null, hotkey: null, edit: null } })));
  if (sound) openEditor(sound.id);
}

export function songMenu(ids: Id[]): MenuItem[] {
  const song = ids.length === 1 ? decks.byId.get(ids[0]) : undefined;
  const queueing: MenuItem[] = [
    { label: t("dj.playNext"), icon: "playNext", run: () => enqueue(ids, true) },
    { label: t("dj.addToQueue"), icon: "queueAdd", run: () => enqueue(ids) },
  ];
  const deleting: MenuItem = { label: t("action.delete"), icon: "trash", danger: true, divided: true, run: () => ask({ type: "delete", ids }) };
  if (!song) return [...queueing, { label: t("dj.useForMashup"), icon: "weave", run: () => useForMashup(ids) }, deleting];
  const { id } = song;
  const onDecks: MenuItem[] = decks.sides.map((side) => ({ label: t("dj.loadOn", { deck: LETTERS[side] }), dot: COLORS[side], run: () => load(side, id) }));
  const used = mash.songs.includes(id);
  return [
    { label: t("dj.edit"), note: t("dj.editNote"), icon: "scissors", run: () => ask({ type: "edit", id }) },
    { label: t("action.rename"), icon: "pencil", run: () => ask({ type: "rename", id }) },
    {
      label: t("dj.grid.title"), icon: "metronome",
      items: [
        { label: t("dj.grid.half"), run: () => now(call("dj_song_pace", { id, twice: false })) },
        { label: t("dj.grid.double"), run: () => now(call("dj_song_pace", { id, twice: true })) },
      ],
    },
    ...(onDecks.length > 2 ? [{ label: t("dj.onDeck"), icon: "disc" as const, divided: true, items: onDecks }] : onDecks.map((item, at) => ({ ...item, divided: !at }))),
    { label: t(used ? "dj.notForMashup" : "dj.useForMashup"), icon: "weave", run: () => (used ? out(id) : useForMashup([id])) },
    ...queueing,
    { label: t("dj.toEditor"), icon: "tracks", divided: true, run: () => toEditor(song) },
    ...(song.place.type === "sound" && !song.edit ? [] : [{ label: t("dj.toSounds"), icon: "plus" as const, run: () => toSounds(id) }]),
    ...(song.split || id in stems.busy ? [] : [{ label: t("dj.splitShort"), icon: "people" as const, run: () => splitSong(id) }]),
    deleting,
  ];
}

function useForMashup(ids: Id[]) {
  for (const id of ids) put(id);
  if (!decks.mashing) toast(t("dj.usedForMashup", { count: mash.songs.length }), { action: { label: t("dj.mash.toIt"), run: () => decks.showMashup() } });
}

export async function remove(ids: Id[]) {
  if ((await attempt(call("dj_remove", { ids }).then(() => true))) !== true) return;
  // What was made of them is gone as well.
  lose(ids);
  decks.songs = decks.songs.filter((song) => !ids.includes(song.id));
  decks.queue = decks.queue.filter((id) => !ids.includes(id));
}
