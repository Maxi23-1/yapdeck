// How the mashup is doing. Small, because the bar at the top shows it wherever the user is.

import { call, listen } from "../lib/bridge";
import { t } from "../lib/i18n.svelte";
import { app, describe, toast } from "../lib/state.svelte";
import type { MashupState } from "./api";
import { Countdown } from "./countdown";

const PLACE = "dj.mashing";

class News {
  state = $state.raw<MashupState>({ making: null, made: null, failed: null });
  /** Seconds that are left, which only ever get fewer. */
  left = $state<number | null>(null);
  /** The part that is done, 0 to 1. */
  done = $state(0);
  /** It is ready, and nobody has seen it yet. */
  fresh = $state(false);
  /** The DJ page shows mashups instead of the decks. */
  mashing = $state(sessionStorage.getItem(PLACE) === "1");

  show(mashing: boolean) {
    this.mashing = mashing;
    sessionStorage.setItem(PLACE, mashing ? "1" : "0");
    if (mashing) this.fresh = false;
  }
}

export const news = new News();

const countdown = new Countdown();
let timer: ReturnType<typeof setInterval> | undefined;

const isWatched = () => app.page === "dj" && news.mashing;

/** The sound editor makes its own, and shows them itself. */
const ours = <T extends { place: string }>(one: T | null) => (one?.place === "dj" ? one : null);

export function take(state: MashupState) {
  const before = news.state;
  const { failed } = state;
  const [making, made] = [ours(state.making), ours(state.made)];
  news.state = { making, made, failed };
  if (making) {
    const again = before.making?.wish.seed !== making.wish.seed;
    if (again) countdown.start();
    countdown.report(making.left, performance.now());
    news.done = again ? making.progress : Math.max(news.done, making.progress);
    news.fresh = false;
    timer ??= setInterval(tick, 500);
    tick();
    return;
  }
  clearInterval(timer);
  timer = undefined;
  news.left = null;
  if (!before.making || isWatched()) return;
  if (failed) toast(describe({ kind: failed }), { tone: "bad" });
  else if (made && made.id !== before.made?.id) {
    news.fresh = true;
    toast(t("dj.mash.ready"), { action: { label: t("dj.mash.toIt"), run: goThere } });
  }
}

const tick = () => (news.left = countdown.at(performance.now()));

export function goThere() {
  news.show(true);
  app.page = "dj";
}

listen("djMashup", take);
/** A window that was opened again knows nothing yet. */
export const catchUp = () => call("dj_mashup_state").then((state) => state && take(state)).catch(() => {});
