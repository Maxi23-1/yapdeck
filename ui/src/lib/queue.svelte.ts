// The queue and the playlists, as the window sees and changes them.

import type { Id, Playlist, QueueEntry, QueueState, Sound } from "./api";
import { call } from "./bridge";
import { clock, t, tn } from "./i18n.svelte";
import type { MenuItem } from "./menu.svelte";
import { PALETTE } from "./palette";
import { app, attempt, describe, toast } from "./state.svelte";

/** In front of an entry of the queue, at its end if there is none, or into a playlist. */
type Drop = { queue: number | null } | { playlist: Id };

/** An entry together with its sound. Those whose sound was deleted are not shown. */
export interface Turn extends QueueEntry {
  key: number;
  item: Sound;
}

class Queue {
  open = $state(false);
  tab = $state<"queue" | "playlists">("queue");
  /** Where sounds that are being dragged would land. */
  drop = $state.raw<Drop | null>(null);

  live = $derived(app.queue.status !== "stopped");
  #turns = $derived.by(() => {
    const { entries, at } = app.queue;
    // Stopped or not, the entry at hand is the one on show.
    const known = (list: QueueEntry[]): Turn[] =>
      list.flatMap((entry) => {
        const item = app.byId.get(entry.sound);
        return item ? [{ ...entry, key: entry.id, item }] : [];
      });
    const [current, ...coming] = known(entries.slice(at));
    return { played: known(entries.slice(0, at)), current: current ?? null, coming };
  });
  played = $derived(this.#turns.played);
  /** What plays, or would if the queue went on. */
  current = $derived(this.#turns.current);
  coming = $derived(this.#turns.coming);
  /** How many have yet to begin. */
  waiting = $derived((this.current ? 1 : 0) + this.coming.length - (this.live ? 1 : 0));
  playing = $derived(app.playing.find((item) => item.id === app.queue.playing) ?? null);
}

export const queue = new Queue();

export const totalTime = (sounds: Sound[]) => clock(sounds.reduce((sum, sound) => sum + sound.duration, 0));

// Adding

async function add(sounds: Id[], next: boolean): Promise<number[]> {
  if (!sounds.length) return [];
  const entries = (await attempt(call("queue_add", { sounds, next }))) ?? [];
  if (!entries.length) return entries;
  const text = next ? tn("queue.addedNext", sounds.length) : tn("queue.added", sounds.length);
  // It does not start by itself: others may be listening.
  const action = queue.live ? undefined : { label: t("queue.play"), run: () => attempt(call("queue_play", { entry: null })) };
  if (!queue.open || !queue.live) toast(text, { action });
  return entries;
}

/** Puts sounds in front of everything that comes. */
export const playNext = (sounds: Id[]) => add(sounds, true);

/** Puts sounds at the end. */
export const addToQueue = (sounds: Id[]) => add(sounds, false);

/** Call while sounds are dragged, with what is under the pointer. */
export function aimDrop(under: Element | null | undefined) {
  const target = under?.closest<HTMLElement>("[data-queue], [data-playlist]");
  const { queue: before, playlist } = target?.dataset ?? {};
  const drop: Drop | null = playlist ? { playlist } : before === undefined ? null : { queue: before ? Number(before) : null };
  if (JSON.stringify(drop) !== JSON.stringify(queue.drop)) queue.drop = drop;
}

/** Lets go of them there. */
export async function dropSounds(sounds: Id[]) {
  const { drop } = queue;
  queue.drop = null;
  if (!drop) return;
  if ("playlist" in drop) {
    const playlist = app.playlists.find((item) => item.id === drop.playlist);
    if (playlist) await addToPlaylist(playlist, sounds);
    return;
  }
  const entries = await addToQueue(sounds);
  if (drop.queue !== null && entries.length) await attempt(call("queue_move", { entries, before: drop.queue }));
}

/** The entries of every menu that is about sounds. */
export function queueItems(sounds: Id[], divided = false): MenuItem[] {
  return [
    { label: t("queue.next"), icon: "playNext", divided, run: () => playNext(sounds) },
    { label: t("queue.add"), icon: "queueAdd", run: () => addToQueue(sounds) },
    { label: t("playlist.addTo"), icon: "playlist", items: () => playlistItems(sounds) },
  ];
}

function playlistItems(sounds: Id[]): MenuItem[] {
  return [
    ...app.playlists.map((item) => ({ label: item.name, dot: PALETTE[item.color % PALETTE.length], run: () => addToPlaylist(item, sounds) })),
    {
      label: t("playlist.new"),
      icon: "plus" as const,
      divided: app.playlists.length > 0,
      run: () => (app.sheet = { type: "playlist", playlist: null, adding: sounds }),
    },
  ];
}

// Steering

export const setQueue = (options: Partial<Pick<QueueState, "shuffle" | "repeat" | "between">>) => {
  app.queue = { ...app.queue, ...options };
  return attempt(call("queue_options", { options }));
};

export const isRunning = () => app.queue.status === "playing" || app.queue.status === "waiting";

export const togglePause = () => attempt(isRunning() ? call("queue_pause", { paused: true }) : call("queue_play", { entry: null }));

export function moveEntries(entries: number[], before: number | null) {
  // Shown at once. The answer brings the same order.
  const moved = new Set(entries);
  const rest = app.queue.entries.filter((entry) => !moved.has(entry.id));
  const at = before === null ? rest.length : rest.findIndex((entry) => entry.id === before);
  if (at < 0) return;
  rest.splice(at, 0, ...app.queue.entries.filter((entry) => moved.has(entry.id)));
  app.queue = { ...app.queue, entries: rest };
  attempt(call("queue_move", { entries, before }));
}

const undoable = (text: string) => toast(text, { action: { label: t("action.undo"), run: () => attempt(call("queue_undo")) } });

export const removeEntries = (entries: number[]) => attempt(call("queue_remove", { entries }));

export async function clearQueue() {
  if (await attempt(call("queue_clear").then(() => true))) undoable(t("queue.cleared"));
}

// Playlists

/** Its sounds, with a name of its own for each place, because one may be in it twice. */
export function placesOf(playlist: Playlist): { key: number; item: Sound }[] {
  return playlist.sounds.flatMap((id, key) => {
    const item = app.byId.get(id);
    return item ? [{ key, item }] : [];
  });
}

export async function playPlaylist(playlist: Playlist, first: number | null = null, shuffle: boolean | null = null) {
  const lost = queue.coming.length;
  const done = await attempt(call("play_playlist", { id: playlist.id, first, shuffle }).then(() => true));
  if (done && lost) undoable(t("queue.replaced"));
}

/** Shown at once, and taken back if it could not be saved. */
export async function changePlaylist(id: Id, patch: Partial<Playlist>): Promise<boolean> {
  const before = app.playlists;
  app.playlists = before.map((item) => (item.id === id ? { ...item, ...patch } : item));
  try {
    await call("update_playlist", { id, patch });
    return true;
  } catch (error) {
    app.playlists = before;
    toast(describe(error), { tone: "bad" });
    return false;
  }
}

export async function addToPlaylist({ id, name, sounds: before }: Playlist, sounds: Id[]) {
  if (!(await changePlaylist(id, { sounds: [...before, ...sounds] }))) return;
  toast(tn("playlist.added", sounds.length, { name }), {
    action: { label: t("action.undo"), run: () => changePlaylist(id, { sounds: before }) },
  });
}

export async function deletePlaylist(playlist: Playlist) {
  const at = app.playlists.findIndex((item) => item.id === playlist.id);
  if (app.shelf === playlist.id) app.shelf = "all";
  if (!(await attempt(call("delete_playlist", { id: playlist.id }).then(() => true)))) return;
  toast(t("playlist.deleted", { name: playlist.name }), {
    action: { label: t("action.undo"), run: () => attempt(call("restore_playlist", { playlist: $state.snapshot(playlist) as Playlist, at })) },
  });
}

export function movePlaylist(id: Id, before: Id | null) {
  const moved = app.playlists.find((item) => item.id === id);
  const rest = app.playlists.filter((item) => item.id !== id);
  const at = before === null ? rest.length : rest.findIndex((item) => item.id === before);
  if (!moved || at < 0) return;
  rest.splice(at, 0, moved);
  app.playlists = rest;
  attempt(call("reorder_playlists", { ids: rest.map((item) => item.id) }));
}

export function playlistMenu(playlist: Playlist): MenuItem[] {
  const sounds = playlist.sounds.filter((id) => app.byId.has(id));
  const full: MenuItem[] = [
    { label: t("playlist.play"), icon: "play", run: () => playPlaylist(playlist) },
    { label: t("playlist.shuffle"), icon: "shuffle", run: () => playPlaylist(playlist, null, true) },
    { label: t("queue.next"), icon: "playNext", divided: true, run: () => playNext(sounds) },
    { label: t("queue.add"), icon: "queueAdd", run: () => addToQueue(sounds) },
  ];
  return [
    ...(sounds.length ? full : []),
    { label: t("action.edit"), icon: "pencil", divided: sounds.length > 0, run: () => (app.sheet = { type: "playlist", playlist }) },
    { label: t("playlist.delete"), icon: "trash", danger: true, divided: true, run: () => deletePlaylist(playlist) },
  ];
}
