// Starting afresh while nobody looks. The browser engine never gives back everything it took, so the
// page is loaded again once it has grown far beyond its usual size, and is then where it was.

import { listen } from "./bridge";
import { menu } from "./menu.svelte";
import { app, isWorking, toasts, type Page } from "./state.svelte";

const KEY = "place";

interface Place {
  page: Page;
  shelf: string;
  section: string;
  /** What was scrolled: where it is among the elements of the page, and how far. */
  scrolls: [number, number, number][];
}

/** These have their own state, which would be lost, such as what can be undone. */
const KEPT: string[] = ["editor", "dj"];

const inside = () => [...document.querySelectorAll<HTMLElement>("main *")];

/** Whether somebody could miss something that is on screen now. */
function isIdle(): boolean {
  const written = [...document.querySelectorAll<HTMLInputElement>("input:not([type=range]), textarea")].some((field) => field.value);
  return (
    app.settings.onboarded &&
    !KEPT.includes(app.page) &&
    !app.sheet &&
    !menu.open &&
    !toasts.length &&
    !app.playing.length &&
    !(app.imports && !app.imports.finished) &&
    !isWorking() &&
    !written &&
    !document.querySelector("dialog, [data-selection-bar]")
  );
}

function refresh() {
  if (!isIdle()) return;
  const scrolls = inside().flatMap((node, at): Place["scrolls"] => (node.scrollTop || node.scrollLeft ? [[at, node.scrollTop, node.scrollLeft]] : []));
  const place: Place = { page: app.page, shelf: app.shelf, section: app.settingsSection, scrolls };
  sessionStorage.setItem(KEY, JSON.stringify(place));
  location.reload();
}

/** Goes back to where the page was before it was loaded again. Call it once it is shown. */
export function settle() {
  listen("heavy", refresh);
  const saved = sessionStorage.getItem(KEY);
  if (!saved) return;
  sessionStorage.removeItem(KEY);
  const { page, shelf, section, scrolls } = JSON.parse(saved) as Place;
  Object.assign(app, { page, shelf, settingsSection: section });
  // The page and its lists take a few frames to reach their full height.
  let frames = 20;
  const scroll = () => {
    const nodes = inside();
    for (const [at, top, left] of scrolls) nodes[at]?.scrollTo(left, top);
    const there = scrolls.every(([at, top]) => Math.abs((nodes[at]?.scrollTop ?? 0) - top) < 2);
    if (!there && --frames) requestAnimationFrame(scroll);
  };
  requestAnimationFrame(scroll);
}
