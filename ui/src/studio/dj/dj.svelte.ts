// What the sound editor has of a DJ. Every action is one step of undo, and as long as nothing else was
// changed since, it can be exchanged for another version of itself.

import type { DropKind } from "../../dj/api";
import { installStems, stems } from "../../dj/split.svelte";
import type { AppError, DropWish, Dropped, Id, Join, Joined, MixStyle, Moment, Project, Track } from "../../lib/api";
import { call } from "../../lib/bridge";
import { t, tn, type Key } from "../../lib/i18n.svelte";
import { attempt, describe, toast } from "../../lib/state.svelte";
import { studio } from "../studio.svelte";
import { isMixed, known, meetings, rows, songsOn, takeApart, type Meeting, type Song } from "./songs";

export type Tool = "mix" | "drop" | "mashup" | "split";

/** What was made last, and what it was made of. */
export type Done =
  | { kind: "mix"; before: Track[]; row: Id[]; joins: Join[]; made: Joined[] }
  | { kind: "drop"; before: Track[]; wish: DropWish; made: Omit<Dropped, "project"> };

const OPEN: Join = { style: null, beats: null, best: null, back: null };
/** Heard before and after something, in seconds. */
const [LEAD, TRAIL] = [4, 6];
/** Shorter ones cannot be split into anything useful, in seconds. */
const SPLITTABLE = 3;
/** What a recording is called where songs are taken apart. */
const guest = (media: Id) => `guest-${media}`;

class StudioDj {
  tool = $state<Tool>("mix");
  /** Which of the mixes in a row is being looked at. */
  active = $state(0);
  /** Beats to build up a drop. */
  beats = $state(8);
  jump = $state(false);
  /** The last drop is good as it is, and the next one goes elsewhere. */
  another = $state(false);
  /** `null` until the songs were listened to. */
  moments = $state.raw<Moment[] | null>(null);
  /** Recordings that are being split, or wait for it. */
  splitting = $state.raw<Set<Id>>(new Set());
  /** What to do once what splits songs has been downloaded. While it is there, the user is asked. */
  asking = $state.raw<(() => void) | null>(null);

  /** By the tracks that came out, which stay the same through undoing and doing it again. */
  #done = new WeakMap<Track[], Done>();
  #turn = 0;
  #heard: Track[] | null = null;

  done = $derived.by((): Done | null => (studio.project ? (this.#done.get(studio.project.tracks) ?? null) : null));
  songs = $derived(studio.project ? songsOn(studio.project) : []);
  meetings = $derived(meetings(this.songs));
  /** What can be mixed all at once: what was mixed long ago stays as it is. */
  rows = $derived(rows(this.meetings.filter((meeting) => !isMixed(meeting) || this.joinOf(meeting) >= 0)));
  /** Whatever could be split, or was. */
  whole = $derived(studio.project ? songsOn(studio.project, SPLITTABLE) : []);

  show(tool: Tool) {
    this.tool = tool;
    studio.showPanel("dj");
  }

  title = (song: Song) => song.first.name || studio.media.get(song.media)?.name || t("studio.untitled");
  progress = (media: Id) => stems.busy[guest(media)] ?? 0;

  #names = (): Record<string, string> =>
    Object.fromEntries((["effects", "riser", "fall", "roll", "impact", "groove", "stutter", "tape", "tease", "echo", "spin", "heart", "siren"] as const).map((key) => [key, t(`studio.dj.sound.${key}`)]));

  /** The project as it was before the last action, with everything else as it is now. */
  #before = (tracks: Track[]): Project => ({ ...studio.project!, tracks });

  /** Keeps what came back, as a step of its own or in place of the last one. */
  #keep(project: Project, done: Done, again: boolean) {
    const next: Project = { ...studio.project!, tracks: project.tracks, media: known(studio.project!.media, project.media) };
    this.#done.set(next.tracks, done);
    studio.select([]);
    if (again) studio.exchange(next);
    else studio.commit(next);
  }

  /**
   * Runs something slow. The result does not count if somebody went on working meanwhile. `split` is
   * offered when a song has to be in parts for it.
   */
  async #work<T>(label: Key, work: () => Promise<T>, split?: () => void): Promise<T | undefined> {
    const turn = ++this.#turn;
    studio.settle();
    studio.busy = label;
    await studio.flush();
    const tracks = studio.project?.tracks;
    try {
      const result = await work();
      if (turn !== this.#turn) return;
      if (studio.project?.tracks === tracks) return result;
      toast(t("studio.dj.changed"));
    } catch (error) {
      if (turn !== this.#turn) return;
      if (split && (error as AppError).kind === "needsParts") toast(describe(error), { action: { label: t("studio.dj.takeApart"), run: split } });
      else toast(describe(error), { tone: "bad" });
    } finally {
      if (turn === this.#turn) studio.busy = null;
    }
  }

  /** Lets the user hear a moment of the project. Only in the headphones. */
  listenTo(from: number, to: number) {
    const [start, end] = [Math.max(0, from - LEAD), Math.min(studio.length, to + TRAIL)];
    studio.view.show(start, end);
    studio.play({ at: start, until: end, quiet: true });
  }

  /** The last action once more. */
  again() {
    const { done } = this;
    if (done?.kind === "mix") this.listenTo(done.made[this.active].from, done.made[this.active].to);
    else if (done) this.listenTo(done.made.from, this.#calm(done.made));
  }

  // Mixes

  /** Which of the mixes that were made last is the one between two songs, or -1. */
  joinOf([first, second]: Meeting): number {
    const { done } = this;
    if (done?.kind !== "mix") return -1;
    return done.made.findIndex(({ clips }) => first.ids.includes(clips[0]) && second.ids.includes(clips[1]));
  }

  async #mix(before: Track[], row: Id[], joins: Join[], active: number, again: boolean) {
    const project = this.#before(before);
    const made = await this.#work("studio.dj.mixing", () => call("studio_mix", { project, row, joins, names: this.#names() }), () => this.#splitFirst(before, row, joins));
    if (!made) return;
    this.active = active;
    this.#keep(made.project, { kind: "mix", before, row, joins, made: made.joins }, again);
    this.again();
  }

  /** Splits the songs whose singers are to stay, and mixes the row after that. */
  #splitFirst(before: Track[], row: Id[], joins: Join[]) {
    // As it was before the mix, whose lines and cuts would only be in the way.
    if (this.done?.before === before) studio.undo();
    if (studio.tracks !== before) return void toast(t("studio.dj.changed"));
    const songs = row.map((id) => this.whole.find((song) => song.ids.includes(id))!);
    const singing = joins.flatMap(({ style }, at) => (style === "singer" ? [songs[at]] : []));
    this.show("split");
    this.split(singing, () => {
      const now = songs.map((song) => this.whole.find((other) => other.media === song.media && Math.abs(other.start - song.start) < 0.01));
      if (!now.every((song) => song !== undefined)) return;
      this.show("mix");
      this.#mix(studio.tracks, now.map((song, at) => (at ? song.first.id : song.last.id)), joins, Math.max(0, joins.findIndex(({ style }) => style === "singer")), false);
    });
  }

  /** Mixes two songs, with whatever style fits best unless there is a wish. */
  mix(meeting: Meeting, style: MixStyle | null = null) {
    const { done } = this;
    const [first, second] = meeting;
    const at = this.joinOf(meeting);
    if (at >= 0) return this.changeMix(at, { style });
    const join = { ...OPEN, style };
    // A row that was mixed just now grows, so that all of its ways can still be changed.
    if (done?.kind === "mix") {
      if (first.ids.includes(done.made.at(-1)!.clips[1])) return this.#mix(done.before, [...done.row, second.first.id], [...done.joins, join], done.joins.length, true);
      if (second.ids.includes(done.made[0].clips[0])) return this.#mix(done.before, [first.last.id, ...done.row], [join, ...done.joins], 0, true);
    }
    return this.#mix(studio.tracks, [first.last.id, second.first.id], [join], 0, false);
  }

  /** Mixes a whole row of songs, one into the next. */
  mixAll(row: Song[]) {
    const { done } = this;
    const idsOf = (songs: Song[]) => songs.map((song, index) => (index ? song.first.id : song.last.id));
    if (done?.kind === "mix" && row.some((song) => song.ids.some((id) => done.row.includes(id)))) {
      // Some of them were mixed just now. They stay as they are, and the others join them.
      const before = rows(meetings(songsOn(this.#before(done.before)))).find((songs) => songs.some((song) => song.ids.includes(done.row[0])));
      if (before && before.length > done.row.length) {
        const joins = before.slice(1).map((_, at) => {
          const known = done.row.findIndex((id) => before[at].ids.includes(id));
          return done.joins[known] ?? { ...OPEN };
        });
        return this.#mix(done.before, idsOf(before), joins, 0, true);
      }
    }
    return this.#mix(studio.tracks, idsOf(row), row.slice(1).map(() => ({ ...OPEN })), 0, false);
  }

  /** Changes one of the mixes that were made last. */
  changeMix(index: number, change: Partial<Join>) {
    const { done } = this;
    if (done?.kind !== "mix") return;
    // Another style brings its own length. Everything else stays as it was made.
    const { style, beats } = done.made[index];
    const { best, back } = done.joins[index];
    const now: Join = "style" in change ? { ...OPEN, back } : { style, beats, best, back };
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

  /** What comes after the first seconds of a drop sounds like the song did before. */
  #calm = ({ at, until }: { at: number; until: number }) => Math.min(until, at + 4);

  async #drop(before: Track[], wish: DropWish, again: boolean) {
    const project = this.#before(before);
    const made = await this.#work("studio.dj.dropping", () => call("studio_drop", { project, wish, names: this.#names() }));
    if (!made) return;
    const { project: next, ...about } = made;
    const { moments } = this;
    this.#keep(next, { kind: "drop", before, wish: { ...wish, at: about.at }, made: about }, again);
    this.another = false;
    // The songs are still where they were, and so are their good places.
    if (!about.jumped && moments) [this.moments, this.#heard] = [moments, studio.tracks];
    this.again();
  }

  /** The drop that was made last, unless the next one is meant to go elsewhere. */
  drops = $derived(this.done?.kind === "drop" && !this.another ? this.done : null);

  /** At the cursor, unless there is one that can be changed. */
  drop(kind: DropKind) {
    if (this.drops) return this.changeDrop({ kind });
    return this.dropAt(studio.cursor, kind);
  }

  dropAt(at: number, kind: DropKind) {
    return this.#drop(studio.tracks, { at, kind, beats: this.beats, clips: [...studio.clips], jump: this.jump }, false);
  }

  changeDrop(change: Partial<DropWish>) {
    if (change.beats) this.beats = change.beats;
    if (change.jump !== undefined) this.jump = change.jump;
    const { drops } = this;
    if (drops) return this.#drop(drops.before, { ...drops.wish, ...change }, true);
  }

  /** By bars, forwards or back. */
  moveDrop(bars: number) {
    const { drops } = this;
    if (!drops) return;
    const { at, from, beats } = drops.made;
    return this.changeDrop({ at: Math.max(0, at + ((at - from) / beats) * 4 * bars) });
  }

  // Taking songs apart

  /** Asks for the download first if it is missing. `then` follows if all of them could be split. */
  async split(songs: Song[], then?: () => void) {
    const ready = await attempt(call("dj_stems_ready"));
    if (ready === undefined) return;
    if (!ready) {
      this.asking = () => this.split(songs, then);
      this.show("split");
      return;
    }
    const wanted = songs.filter((song) => !song.hasParts && !this.splitting.has(song.media));
    const id = studio.project?.id;
    this.splitting = new Set([...this.splitting, ...wanted.map((song) => song.media)]);
    let done = 0;
    for (const song of wanted) {
      const media = studio.media.get(song.media);
      // Called off before its turn came.
      if (!media || !this.splitting.has(song.media)) continue;
      await studio.flush();
      const parts = await attempt(call("studio_split", { media }));
      this.#unsplit(song.media);
      if (!parts || studio.project?.id !== id) continue;
      // It may have been cut or copied meanwhile.
      const clips = new Set(studio.tracks.flatMap((track) => track.clips.filter((clip) => song.ids.includes(clip.id)).map((clip) => clip.id)));
      const names = (["voice", "drums", "bass", "rest"] as const).map((part) => t(`dj.stem.${part}`));
      studio.settle();
      const apart = takeApart(studio.project!, clips, parts, names, studio.freeColor);
      if (!apart.ids.size) continue;
      studio.commit(apart.project);
      done++;
    }
    if (then && done === wanted.length) then();
    else if (done) toast(tn("studio.dj.splitDone", done));
  }

  /** Takes the singer out of what is chosen. Asks for the download first if it is missing. */
  async karaoke() {
    const ready = await attempt(call("dj_stems_ready"));
    if (ready === undefined) return;
    if (ready) return studio.run({ type: "karaoke" }, "studio.splitting");
    this.asking = () => {
      studio.showPanel("adjust");
      this.karaoke();
    };
    this.show("split");
  }

  #unsplit(media: Id) {
    this.splitting = new Set([...this.splitting].filter((other) => other !== media));
  }

  cancelSplit(media: Id) {
    this.#unsplit(media);
    call("dj_cancel_split", { id: guest(media) }).catch(() => {});
  }

  /** Downloads what splits songs, and goes on with what waited for it. */
  async fetch() {
    const next = this.asking;
    await installStems();
    if (!(await call("dj_stems_ready").catch(() => false))) return;
    this.asking = null;
    next?.();
  }
}

export const dj = new StudioDj();
