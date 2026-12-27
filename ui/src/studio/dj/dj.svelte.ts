// What the sound editor has of a DJ. Every action is one step of undo, and as long as nothing else was
// changed since, it can be exchanged for another version of itself.

import type { DropKind, DropWish, Dropped, Id, Join, Joined, MixStyle, Moment, Project, Track } from "../../lib/api";
import { call, listen } from "../../lib/bridge";
import { t, tn, type Key } from "../../lib/i18n.svelte";
import { attempt, describe, toast } from "../../lib/state.svelte";
import { studio } from "../studio.svelte";
import { known, meetings, rows, songsOn, takeApart, type Meeting, type Song } from "./songs";

export type Tool = "mix" | "drop" | "mashup" | "split";

/** What was made last, and what it was made of. */
export type Done =
  | { kind: "mix"; before: Track[]; row: Id[]; joins: Join[]; made: Joined[] }
  | { kind: "drop"; before: Track[]; wish: DropWish; made: Omit<Dropped, "project"> };

const OPEN: Join = { style: null, beats: null, best: null, back: null };
/** Heard before and after something, in seconds. */
const [LEAD, TRAIL] = [4, 6];
/** What a song is called where it is split. */
const GUEST = "guest-";

class StudioDj {
  tool = $state<Tool>("mix");
  /** Which of the mixes in a row is being looked at. */
  active = $state(0);
  /** What is going on, to say so. */
  busy = $state<Key | null>(null);
  /** Beats to build up a drop. */
  beats = $state(8);
  jump = $state(false);
  /** `null` until the songs were listened to. */
  moments = $state.raw<Moment[] | null>(null);
  /** How far each recording that is being split is, 0 to 1. */
  splitting = $state<Record<Id, number>>({});
  /** What to do once what splits songs has been downloaded. While it is there, the user is asked. */
  asking = $state.raw<(() => void) | null>(null);
  /** How much of it was downloaded, 0 to 1. */
  fetched = $state<number | null>(null);

  /** By the tracks that came out, which stay the same through undoing and doing it again. */
  #done = new WeakMap<Track[], Done>();
  #turn = 0;
  #heard: Track[] | null = null;
  #listening = false;

  done = $derived.by((): Done | null => (studio.project ? (this.#done.get(studio.project.tracks) ?? null) : null));
  songs = $derived(studio.project ? songsOn(studio.project) : []);
  meetings = $derived(meetings(this.songs));

  names = (): Record<string, string> =>
    Object.fromEntries((["effects", "riser", "fall", "roll", "impact", "groove", "stutter", "tape", "tease"] as const).map((key) => [key, t(`studio.dj.sound.${key}`)]));

  async #hear() {
    if (this.#listening) return;
    this.#listening = true;
    await listen("djSplit", ({ id, progress }) => {
      const media = id.slice(GUEST.length);
      if (!id.startsWith(GUEST) || !(media in this.splitting)) return;
      if (progress !== null) this.splitting[media] = progress;
    });
    await listen("djStems", (progress) => (this.fetched = this.fetched === null ? null : progress));
  }

  show(tool: Tool) {
    this.tool = tool;
    studio.showPanel("dj");
  }

  /** The project as it was before the last action, with everything else as it is now. */
  #before(tracks: Track[]): Project {
    return { ...studio.project!, tracks };
  }

  /** Keeps what came back, as a step of its own or in place of the last one. */
  #keep(project: Project, done: Done, again: boolean) {
    const next: Project = { ...studio.project!, tracks: project.tracks, media: known(studio.project!.media, project.media) };
    this.#done.set(next.tracks, done);
    if (again) studio.exchange(next);
    else studio.commit(next);
    studio.select([]);
  }

  /** Runs something slow and drops the result if somebody went on working meanwhile. */
  async #work<T>(label: Key, work: () => Promise<T>): Promise<T | undefined> {
    const turn = ++this.#turn;
    this.busy = label;
    await studio.flush();
    const tracks = studio.project?.tracks;
    try {
      const result = await work();
      return turn === this.#turn && studio.project?.tracks === tracks ? result : undefined;
    } catch (error) {
      if (turn !== this.#turn) return;
      const { kind } = error as { kind?: string };
      if (kind === "needsParts") toast(t("studio.dj.needsParts"), { action: { label: t("studio.dj.split"), run: () => this.show("split") } });
      else toast(kind === "tooShort" ? t("studio.dj.tooShort") : describe(error), { tone: "bad" });
    } finally {
      if (turn === this.#turn) this.busy = null;
    }
  }

  /** Lets the user hear a moment of the project. */
  listenTo(from: number, to: number) {
    const [start, end] = [Math.max(0, from - LEAD), Math.min(studio.length, to + TRAIL)];
    studio.view.show(start, end);
    studio.play({ at: start, until: end, quiet: true });
  }

  // Mixes

  /** The way between two songs that was made last, if it still stands. */
  joinOf([first, second]: Meeting): number {
    const { done } = this;
    if (done?.kind !== "mix") return -1;
    return done.made.findIndex(({ clips }) => first.ids.includes(clips[0]) && second.ids.includes(clips[1]));
  }

  async #mix(before: Track[], row: Id[], joins: Join[], active: number, again: boolean) {
    const project = this.#before(before);
    const made = await this.#work("studio.dj.mixing", () => call("studio_mix", { project, row, joins, names: this.names() }));
    if (!made) return;
    this.active = active;
    this.#keep(made.project, { kind: "mix", before, row, joins, made: made.joins }, again);
    const join = made.joins[active];
    this.listenTo(join.from, join.to);
  }

  /** Mixes two songs, with whatever style fits best unless there is a wish. */
  mix([first, second]: Meeting, style: MixStyle | null = null) {
    const { done } = this;
    const join = { ...OPEN, style };
    // A row that was mixed just now grows, so that all of its ways can still be changed.
    if (done?.kind === "mix") {
      if (first.ids.includes(done.made.at(-1)!.clips[1])) return this.#mix(done.before, [...done.row, second.first.id], [...done.joins, join], done.joins.length, true);
      if (second.ids.includes(done.row[0]) || second.ids.includes(done.made[0].clips[0])) return this.#mix(done.before, [first.last.id, ...done.row], [join, ...done.joins], 0, true);
    }
    return this.#mix(studio.tracks, [first.last.id, second.first.id], [join], 0, false);
  }

  /** Mixes a whole row of songs, one into the next. */
  mixAll(row: Song[]) {
    return this.#mix(studio.tracks, row.map((song, index) => (index ? song.first.id : song.last.id)), row.slice(1).map(() => ({ ...OPEN })), 0, false);
  }

  /** Changes one of the mixes that were made last. */
  changeMix(index: number, change: Partial<Join>) {
    const { done } = this;
    if (done?.kind !== "mix") return;
    // What was chosen for it stays, unless another style wants something else.
    const { style, beats, best, back } = done.made[index];
    const now: Join = "style" in change ? { ...done.joins[index], beats: null, best: null } : { style, beats, best, back: done.joins[index].back ?? back };
    return this.#mix(done.before, done.row, done.joins.with(index, { ...now, ...change }), index, true);
  }

  // Drops

  /** Listens to the songs and looks for good places, once for every arrangement. */
  async look() {
    const { tracks } = studio;
    if (this.#heard === tracks || !tracks.length) return;
    this.#heard = tracks;
    await studio.flush();
    const found = await call("studio_moments").catch(() => []);
    if (this.#heard === tracks) this.moments = found;
  }

  async #drop(before: Track[], wish: DropWish, again: boolean) {
    const project = this.#before(before);
    const made = await this.#work("studio.dj.dropping", () => call("studio_drop", { project, wish, names: this.names() }));
    if (!made) return;
    const { project: next, ...about } = made;
    // The way back to normal does not make for better places.
    const { moments } = this;
    this.#keep(next, { kind: "drop", before, wish: { ...wish, at: about.at }, made: about }, again);
    if (!about.jumped && moments) [this.moments, this.#heard] = [moments, studio.tracks];
    studio.cursor = about.at;
    this.listenTo(about.from, about.until - (about.until - about.at) / 2);
  }

  drop(kind: DropKind, at = studio.cursor) {
    return this.#drop(studio.tracks, { at, kind, beats: this.beats, clips: [...studio.clips], jump: this.jump }, false);
  }

  changeDrop(change: Partial<DropWish>) {
    const { done } = this;
    if (done?.kind !== "drop") return;
    if (change.beats) this.beats = change.beats;
    if (change.jump !== undefined) this.jump = change.jump;
    return this.#drop(done.before, { ...done.wish, ...change }, true);
  }

  /** By bars, forwards or back. */
  moveDrop(bars: number) {
    const { done } = this;
    if (done?.kind !== "drop") return;
    const { at, from, beats } = done.made;
    return this.changeDrop({ at: at + ((at - from) / beats) * 4 * bars });
  }

  // Taking songs apart

  /** Asks for the download first if it is missing. `then` comes after all of it. */
  async split(songs: Song[], then?: () => void) {
    await this.#hear();
    const ready = await attempt(call("dj_stems_ready"));
    if (ready === undefined) return;
    if (!ready) return void (this.asking = () => this.split(songs, then));
    const wanted = songs.filter((song) => !song.hasParts && !(song.media in this.splitting));
    const id = studio.project?.id;
    for (const song of wanted) this.splitting[song.media] = 0;
    let done = 0;
    for (const song of wanted) {
      const media = studio.media.get(song.media);
      // Called off before its turn came.
      if (!media || !(song.media in this.splitting)) continue;
      await studio.flush();
      const parts = await attempt(call("studio_split", { media }));
      delete this.splitting[song.media];
      if (!parts || studio.project?.id !== id) continue;
      const clips = new Set(song.ids);
      const names = (["voice", "drums", "bass", "rest"] as const).map((part) => t(`dj.stem.${part}`));
      const apart = takeApart(studio.project!, clips, parts, names, studio.freeColor);
      if (!apart.ids.size) continue;
      studio.commit(apart.project);
      studio.select(apart.ids);
      done++;
    }
    if (done) toast(tn("studio.dj.splitDone", done));
    if (done && done === wanted.length) then?.();
  }

  cancelSplit(media: Id) {
    delete this.splitting[media];
    call("dj_cancel_split", { id: GUEST + media }).catch(() => {});
  }

  /** Downloads what splits songs, and goes on with what waited for it. */
  async fetch() {
    const next = this.asking;
    if (this.fetched !== null || !next) return;
    this.fetched = 0;
    const done = await attempt(call("dj_install_stems").then(() => true));
    this.fetched = null;
    this.asking = null;
    if (done) next();
  }
}

export const dj = new StudioDj();
export { rows };
