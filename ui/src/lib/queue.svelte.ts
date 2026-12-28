// The queue, as the window sees and changes them.

import type { Id, QueueEntry, QueueState, Sound } from "./api";
import { call } from "./bridge";
import { t, tn } from "./i18n.svelte";
import type { MenuItem } from "./menu.svelte";
import { app, attempt, toast } from "./state.svelte";

/** In front of an entry of the queue, or at its end if there is none. */
type Drop = { queue: number | null };

/** An entry together with its sound. Those whose sound was deleted are not shown. */
export interface Turn extends QueueEntry {
  key: number;
  item: Sound;
}

class Queue {
  open = $state(false);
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
  const target = under?.closest<HTMLElement>("[data-queue]");
  const before = target?.dataset.queue;
  const drop: Drop | null = before === undefined ? null : { queue: before ? Number(before) : null };
  if (JSON.stringify(drop) !== JSON.stringify(queue.drop)) queue.drop = drop;
}

/** Lets go of them there. */
export async function dropSounds(sounds: Id[]) {
  const { drop } = queue;
  queue.drop = null;
  if (!drop) return;
  const entries = await addToQueue(sounds);
  if (drop.queue !== null && entries.length) await attempt(call("queue_move", { entries, before: drop.queue }));
}

/** The entries of every menu that is about sounds. */
export function queueItems(sounds: Id[], divided = false): MenuItem[] {
  return [
    { label: t("queue.next"), icon: "playNext", divided, run: () => playNext(sounds) },
    { label: t("queue.add"), icon: "queueAdd", run: () => addToQueue(sounds) },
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

/** Plays these instead of what is in the queue. */
export async function playAll(sounds: Id[], shuffle = false) {
  const lost = queue.coming.length;
  const done = await attempt(call("queue_replace", { sounds, first: null, shuffle }).then(() => true));
  if (done && lost) undoable(t("queue.replaced"));
}
