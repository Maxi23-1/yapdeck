// Telling the voice, the drums, the bass and the rest of a song apart. The program that does it is
// downloaded when somebody wants it for the first time.

import type { Id } from "../lib/api";
import { call, listen } from "../lib/bridge";
import { t } from "../lib/i18n.svelte";
import { attempt, toast } from "../lib/state.svelte";

export const stems = $state({
  /** How far each song is, 0 to 1. */
  busy: {} as Record<Id, number>,
  /** The song that waits for the download to be agreed to. */
  asking: null as Id | null,
  /** How much was downloaded, 0 to 1. */
  progress: null as number | null,
});

let wanted: Id[] = [];

listen("djSplit", ({ id, progress }) => {
  if (progress === null) delete stems.busy[id];
  else stems.busy[id] = progress;
});
listen("djStems", (progress) => (stems.progress = progress));

export async function splitSong(id: Id) {
  if (id in stems.busy) return;
  const ready = await attempt(call("dj_stems_ready"));
  if (ready === undefined) return;
  if (!ready) {
    stems.asking = id;
    return;
  }
  stems.busy[id] = 0;
  const done = await attempt(call("dj_split", { id }));
  delete stems.busy[id];
  if (done) toast(t("dj.splitDone"));
}

export async function installStems() {
  if (stems.progress !== null) return;
  if (stems.asking) wanted.push(stems.asking);
  stems.progress = 0;
  const done = await attempt(call("dj_install_stems").then(() => true));
  stems.progress = null;
  stems.asking = null;
  const songs = wanted;
  wanted = [];
  if (done) for (const id of songs) splitSong(id);
}
