// Mashups of what is in the project. They are made in the background like those of the DJ page, and
// come in as tracks.

import type { DjSong, Making, Mashup, MashupState, Preset, Wish } from "../../dj/api";
import { Countdown } from "../../dj/countdown";
import { MOST, namesOf, newSeed, silly, untouched, without } from "../../dj/wish";
import type { Id, Media } from "../../lib/api";
import { call, listen } from "../../lib/bridge";
import { t } from "../../lib/i18n.svelte";
import { app, attempt, describe, toast } from "../../lib/state.svelte";
import { studio } from "../studio.svelte";
import { dj } from "./dj.svelte";
import { bringIn, known } from "./songs";

/** A recording of the project, or a song of the DJ page. */
export type Pick = { title: string; duration: number } & ({ media: Id; song?: never } | { song: Id; media?: never });

const keyOf = (pick: Pick) => pick.media ?? pick.song!;
/** Shorter ones have nothing to sing or to dance to, in seconds. */
export const LEAST = 15;

class StudioMash {
  /** Songs that were added here and lie nowhere on the timeline. */
  extra = $state.raw<Pick[]>([]);
  /** In the order in which they were chosen. `null` until somebody chooses. */
  #chosen = $state.raw<Id[] | null>(null);
  preset = $state<Preset>("auto");
  choices = $state(untouched());
  /** Asks for the download without which a mashup is only half as good. */
  asking = $state(false);
  /** Seconds that it will take, more or less. */
  guess = $state<number | null>(null);
  making = $state.raw<Making | null>(null);
  made = $state.raw<Mashup | null>(null);
  progress = $state(0);
  left = $state<number | null>(null);

  #countdown = new Countdown();
  #timer: ReturnType<typeof setInterval> | undefined;
  #asked = 0;
  #listening = false;

  /** Everything a mashup can be made of. */
  all = $derived.by((): Pick[] => {
    const seen = new Set<Id>();
    const here = dj.whole.flatMap((song): Pick[] => {
      const duration = studio.media.get(song.media)?.duration ?? 0;
      if (seen.has(song.media) || duration < LEAST) return [];
      seen.add(song.media);
      return [{ media: song.media, title: dj.title(song), duration }];
    });
    return [...here, ...this.extra.filter((pick) => !seen.has(keyOf(pick)))];
  });
  picked = $derived.by((): Pick[] => {
    if (!this.#chosen) return this.all.slice(0, MOST);
    return this.#chosen.flatMap((id) => this.all.find((pick) => keyOf(pick) === id) ?? []);
  });

  /** For whenever somebody looks: what is being made, or was made while they were away. */
  async watch() {
    if (this.#listening) return;
    this.#listening = true;
    await listen("djMashup", (state) => this.#take(state));
    const state = await call("dj_mashup_state").catch(() => null);
    if (state) this.#take(state);
  }

  /** The DJ page makes its own, and shows them itself. */
  #take({ making, made, failed }: MashupState) {
    const before = this.making;
    this.making = making?.place === "studio" ? making : null;
    this.made = made?.place === "studio" ? made : null;
    if (this.making) {
      const again = before?.wish.seed !== this.making.wish.seed;
      if (again) this.#countdown.start();
      this.#countdown.report(this.making.left, performance.now());
      this.progress = again ? this.making.progress : Math.max(this.progress, this.making.progress);
      this.#timer ??= setInterval(() => this.#tick(), 500);
      this.#tick();
      return;
    }
    clearInterval(this.#timer);
    this.#timer = undefined;
    this.left = null;
    if (!before || making) return;
    if (failed) toast(describe({ kind: failed }), { tone: "bad" });
    else if (this.made && !(app.page === "editor" && studio.panelOpen && studio.panel === "dj" && dj.tool === "mashup")) {
      toast(t("dj.mash.ready"), { action: { label: t("dj.mash.toIt"), run: () => ((app.page = "editor"), dj.show("mashup")) } });
    }
  }

  #tick() {
    this.left = this.#countdown.at(performance.now());
  }

  has = (pick: Pick) => this.picked.some((other) => keyOf(other) === keyOf(pick));

  toggle(pick: Pick) {
    const now = this.picked.map(keyOf);
    const place = now.indexOf(keyOf(pick));
    if (place < 0 && now.length >= MOST) return void toast(t("dj.mash.full"));
    if (place >= 0) this.choices = without($state.snapshot(this.choices), place);
    this.#chosen = place < 0 ? [...now, keyOf(pick)] : now.toSpliced(place, 1);
  }

  /** Exactly the recordings behind these clips. */
  choose(clips: Set<Id>) {
    const media = dj.whole.filter((song) => song.ids.some((id) => clips.has(id))).map((song) => song.media);
    const ids = [...new Set(media)].filter((id) => this.all.some((pick) => pick.media === id));
    this.choices = untouched();
    this.#chosen = ids.length > 1 ? ids.slice(0, MOST) : null;
  }

  addSong(song: DjSong) {
    this.#add({ song: song.id, title: song.title, duration: song.duration });
  }

  /** A sound of the library, without a place on the timeline. */
  async addSound(id: Id) {
    const media = await attempt(call("studio_add", { from: { type: "sound", id } }));
    if (!media || !studio.project) return;
    studio.commit({ ...studio.project, media: known(studio.project.media, [media]) });
    this.#add({ media: media.id, title: media.name, duration: media.duration });
  }

  #add(pick: Pick) {
    const now = this.picked.map(keyOf);
    this.extra = [...this.extra.filter((other) => keyOf(other) !== keyOf(pick)), pick];
    if (!now.includes(keyOf(pick)) && now.length < MOST) this.#chosen = [...now, keyOf(pick)];
  }

  /** What the chosen ones are called where mashups are made. */
  async #songs(): Promise<Id[]> {
    const { picked } = this;
    const media = picked.flatMap((pick): Media[] => (pick.media ? [studio.media.get(pick.media)!] : []));
    await studio.flush();
    const guests = media.length ? await call("studio_guests", { media }) : [];
    return picked.map((pick) => pick.song ?? guests[media.findIndex((item) => item.id === pick.media)]);
  }

  /** How long it would take, once the songs stay the same for a moment. */
  async measure() {
    const mine = ++this.#asked;
    const wish: Wish = { ...untouched(), seed: 0, preset: this.preset, seconds: this.choices.seconds };
    if (this.picked.length < 2) return void (this.guess = null);
    await new Promise((done) => setTimeout(done, 250));
    if (mine !== this.#asked) return;
    const measured = async () => call("dj_mashup_time", { songs: await this.#songs(), split: await call("dj_stems_ready"), wish });
    const guess = await measured().catch(() => null);
    if (mine === this.#asked) this.guess = guess;
  }

  /** `split` is null until it is known whether songs can be taken apart. */
  async make(split: boolean | null = null) {
    if (this.picked.length < 2 || this.making) return;
    if (split === null) {
      split = (await attempt(call("dj_stems_ready"))) ?? false;
      if (!split) return void (this.asking = true);
    }
    this.asking = false;
    const songs = await attempt(this.#songs());
    if (!songs) return;
    const wish: Wish = { seed: newSeed(), preset: this.preset, ...$state.snapshot(this.choices) };
    // Shown at once. The first report takes over.
    this.#take({ making: { place: "studio", songs, wish, step: "listen", progress: 0, left: this.guess }, made: this.made, failed: null });
    const asked = await attempt(call("dj_mashup", { songs, wish, split, place: "studio" }).then(() => true));
    if (!asked) this.#take({ making: null, made: null, failed: null });
  }

  stop() {
    this.#take({ making: null, made: this.made, failed: null });
    attempt(call("dj_cancel_mashup"));
  }

  forget() {
    this.made = null;
    call("dj_forget_mashup").catch(() => {});
  }

  /** Into the open project, after everything that is there, or as a project of its own. */
  async take(fresh: boolean) {
    const names = namesOf(silly(this.picked) || t("dj.mashup"));
    studio.busy = "studio.dj.bringing";
    if (fresh) {
      if (await studio.adopt(() => call("studio_take_mashup", { names, fresh }))) this.made = null;
    } else {
      await studio.flush();
      const project = await attempt(call("studio_take_mashup", { names, fresh }));
      if (project && studio.project) {
        studio.settle();
        const at = studio.empty ? 0 : Math.ceil(studio.length) + 1;
        const both = bringIn(studio.project, project, at);
        studio.commit(both.project);
        studio.select(both.ids);
        studio.view.show(at, studio.length);
        this.made = null;
      }
      if (project) studio.play({ at: Math.min(...studio.chosen.map((clip) => clip.start)), quiet: true });
    }
    studio.busy = null;
  }
}

export const mash = new StudioMash();
