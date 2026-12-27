// Dragging things out of the window, into a chat or a folder. Inside the window the pointer drags;
// once it leaves, the system takes over with real files.

import { call } from "./bridge";
import { attempt } from "./state.svelte";

let out = false;

/** Our own files may come back over the window, and are not to be added again. */
export const isDraggingOut = () => out;

export const isOutside = (event: PointerEvent) =>
  event.clientX <= 0 || event.clientY <= 0 || event.clientX >= innerWidth - 1 || event.clientY >= innerHeight - 1;

/** Hands files over while the button is still down. */
export async function dragOut(files: Promise<string[]>) {
  if (out) return;
  out = true;
  const ready = await attempt(files);
  if (ready?.length) await attempt(call("drag_files", { files: ready }));
  // The drop on our own window is reported a little later.
  setTimeout(() => (out = false), 200);
}
