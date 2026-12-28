// Searching the services for sounds, for the Discover page and for the sound editor.

import { SvelteMap } from "svelte/reactivity";
import type { AppError, Draft, SoundHit, SourceId, SourceInfo } from "./api";
import { call } from "./bridge";
import { app, attempt } from "./state.svelte";

export const keyOf = (hit: SoundHit) => `${hit.source}:${hit.id}`;

export class Finder {
  sources = $state.raw<SourceInfo[]>([]);
  source = $state<SourceId>("myinstants");
  query = $state("");
  /** What the results on screen answer: a search, or "" for what is popular. */
  asked = $state("");
  hits = $state.raw<SoundHit[]>([]);
  next = $state<number | null>(null);
  loading = $state(false);
  failure = $state.raw<AppError | null>(null);
  busy = $state<Record<string, "try" | "edit" | "add" | "done">>({});
  #request = 0;
  /** Whoever wanted something from here is gone. */
  #closed = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Sounds that were tried out, so that adding one does not download it again. */
  #tried = new SvelteMap<string, Draft>();

  info = $derived(this.sources.find((item) => item.id === this.source));
  isLink = $derived(/^(https?:\/\/|www\.)\S+$/i.test(this.query.trim()) || /^[\w-]+\.(com|be|link)\/\S+$/i.test(this.query.trim()));

  async start() {
    this.sources = (await attempt(call("sources"))) ?? [];
    this.load();
  }

  async load(page = 1) {
    const mine = ++this.#request;
    this.loading = true;
    this.failure = null;
    if (page === 1) this.hits = [];
    try {
      const { source, asked, info } = this;
      const found = asked
        ? await call("search", { source, query: asked, page })
        : info?.hasTrending
          ? await call("trending", { source, page })
          : { hits: [], next: null };
      if (mine !== this.#request) return;
      const known = new Set(this.hits.map(keyOf));
      this.hits = [...this.hits, ...found.hits.filter((hit) => !known.has(keyOf(hit)))];
      this.next = found.next;
    } catch (error) {
      if (mine === this.#request) this.failure = error as AppError;
    } finally {
      if (mine === this.#request) this.loading = false;
    }
  }

  choose(source: SourceId) {
    this.source = source;
    this.asked = this.isLink ? "" : this.query.trim();
    this.load();
  }

  /** Searches once the typing pauses. */
  typed() {
    clearTimeout(this.#timer);
    if (!this.isLink) this.#timer = setTimeout(() => this.submit(), 450);
  }

  submit() {
    clearTimeout(this.#timer);
    const wanted = this.query.trim();
    if (this.isLink || wanted === this.asked) return;
    this.asked = wanted;
    this.load();
  }

  /** Lets go of what was only tried out. For whoever made the finder, when it goes. */
  close({ silence = false } = {}) {
    clearTimeout(this.#timer);
    this.#request++;
    this.hits = [];
    this.#closed = true;
    for (const { id } of this.#tried.values()) {
      // One that is still heard goes with the window.
      if (silence || !app.playingBySound.has(id)) call("drop_draft", { id }).catch(() => {});
    }
    this.#tried.clear();
  }

  async draft(hit: SoundHit): Promise<Draft> {
    const known = this.#tried.get(keyOf(hit));
    if (known) return known;
    const draft = await call("draft_from_hit", { hit });
    if (this.#closed) {
      call("drop_draft", { id: draft.id }).catch(() => {});
      throw { kind: "declined" } satisfies AppError;
    }
    this.#tried.set(keyOf(hit), draft);
    return draft;
  }

  /** What a result was tried out as, if it was. */
  tried = (hit: SoundHit) => this.#tried.get(keyOf(hit));

  /** For whoever takes the draft over, after which it cannot be used again. */
  async take(hit: SoundHit): Promise<Draft> {
    const draft = await this.draft(hit);
    this.#tried.delete(keyOf(hit));
    return draft;
  }

  async run(hit: SoundHit, step: "try" | "edit" | "add", work: () => Promise<unknown>) {
    const key = keyOf(hit);
    if (this.busy[key] && this.busy[key] !== "done") return;
    this.busy[key] = step;
    const again = () => void this.run(hit, step, work);
    const result = await attempt(orTools(work().then(() => true), again));
    if (result && step === "add") this.busy[key] = "done";
    else delete this.busy[key];
  }

  /** Loads the next page when the end of the list scrolls into view. */
  more = (node: HTMLElement) => {
    const watcher = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting && this.next && !this.loading) this.load(this.next);
    });
    watcher.observe(node);
    return () => watcher.disconnect();
  };
}

/** Offers the missing download instead of only saying that there is one, and then goes on. */
export async function orTools<T>(work: Promise<T>, retry: () => void): Promise<T> {
  try {
    return await work;
  } catch (error) {
    if ((error as AppError)?.kind !== "needsTools") throw error;
    app.sheet = { type: "tools", retry };
    throw { kind: "declined" } satisfies AppError;
  }
}
