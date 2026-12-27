<script lang="ts">
  // The user's sounds and the services, next to the timeline. Everything can be dragged onto it.
  import { onDestroy } from "svelte";
  import type { Id, Sound, SoundHit, SourceId } from "../lib/api";
  import { call } from "../lib/bridge";
  import { dragOut, isOutside } from "../lib/drag";
  import { Finder, keyOf } from "../lib/finder.svelte";
  import { clock, t } from "../lib/i18n.svelte";
  import { PALETTE, hashColor } from "../lib/palette";
  import { app, attempt, describe, soundColor, stopSound } from "../lib/state.svelte";
  import Icon from "../components/Icon.svelte";
  import Logo from "../components/Logo.svelte";
  import SourceIcon from "../components/SourceIcon.svelte";
  import ToolsCard from "../components/ToolsCard.svelte";
  import { studio } from "./studio.svelte";

  let { target }: { target: () => { at: number; track: Id | null } | null } = $props();

  const finder = new Finder();
  let place = $state<"mine" | SourceId>("mine");
  let shelf = $state<"all" | "favorites" | Id>("all");
  let query = $state("");
  let adding = $state<Id | null>(null);

  const plain = (text: string) => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
  const shown = $derived.by(() => {
    const words = plain(query).split(/\s+/).filter(Boolean);
    return app.sounds
      .filter((sound) => (shelf === "all" || (shelf === "favorites" ? sound.favorite : sound.collections.includes(shelf))) && words.every((word) => plain(sound.title).includes(word)))
      .sort((a, b) => b.added - a.added);
  });

  onDestroy(() => finder.close());

  // The names of the services are known from the start, but nothing is asked of them before that.
  $effect(() => {
    call("sources").then((sources) => (finder.sources = sources)).catch(() => {});
  });

  function choose(next: typeof place) {
    place = next;
    if (next === "mine") return;
    finder.query = query;
    finder.choose(next);
  }

  function typed() {
    if (place === "mine") return;
    finder.query = query;
    finder.typed();
  }

  const NO_EDIT = { start: 0, end: null, fade_in: 0, fade_out: 0, speed: 1, pitch: 0, reverse: false, effects: [] };

  /** Only in the headphones: whoever edits does not want to be heard yet. */
  function listen(sound: Sound) {
    if (app.playingBySound.has(sound.id)) return stopSound(sound.id);
    attempt(call("preview_edit", { id: sound.id, edit: sound.edit ?? NO_EDIT, toOthers: false }));
  }
  const tryOut = (hit: SoundHit) =>
    finder.run(hit, "try", async () => {
      const draft = await finder.draft(hit);
      if (app.playingBySound.has(draft.id)) return stopSound(draft.id);
      await call("play_draft", { id: draft.id, toOthers: false });
    });

  async function add(sound: Sound, to: { at?: number | null; track?: Id | null } = {}) {
    adding = sound.id;
    await studio.add({ type: "sound", id: sound.id }, to);
    adding = null;
  }
  const addHit = (hit: SoundHit, to: { at?: number | null; track?: Id | null } = {}) =>
    finder.run(hit, "add", async () => {
      const draft = await finder.draft(hit);
      if (!(await studio.add({ type: "draft", id: draft.id }, to))) throw { kind: "declined" };
    });

  interface Load {
    title: string;
    color: string;
    duration: number | null;
    add: (to: { at?: number | null; track?: Id | null }) => void;
    /** Only what is in the library can leave the window. */
    files?: () => Promise<string[]>;
  }

  function grab(start: PointerEvent, load: Load) {
    if (start.button !== 0 || (start.target as HTMLElement).closest("[data-still]")) return;
    const node = start.currentTarget as HTMLElement;
    const end = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", drop);
      removeEventListener("pointercancel", end);
      removeEventListener("keydown", key, true);
      studio.carried = null;
    };
    const move = (event: PointerEvent) => {
      if (!studio.carried) {
        if (Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < 6) return;
        node.setPointerCapture(event.pointerId);
      }
      if (isOutside(event) && load.files) {
        end();
        return void dragOut(load.files());
      }
      studio.carried = { title: load.title, color: load.color, duration: load.duration, x: event.clientX, y: event.clientY };
    };
    const drop = () => {
      const to = studio.carried && target();
      end();
      if (to) load.add(to);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      end();
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", drop);
    addEventListener("pointercancel", end);
    addEventListener("keydown", key, true);
  }
</script>

<div class="library">
  <div class="places" role="tablist" aria-label={t("discover.sources")}>
    <button role="tab" aria-selected={place === "mine"} aria-label={t("studio.mySounds")} title={t("studio.mySounds")} onclick={() => choose("mine")}><Logo size={22} /></button>
    {#each finder.sources as source (source.id)}
      <button role="tab" aria-selected={place === source.id} aria-label={source.name} title={source.name} onclick={() => choose(source.id)}><SourceIcon id={source.id} size={20} /></button>
    {/each}
  </div>

  <label class="find">
    <Icon name="search" size={17} />
    <input bind:value={query} oninput={typed} onkeydown={(event) => event.key === "Enter" && place !== "mine" && finder.submit()} placeholder={place === "mine" ? t("sounds.search") : t("studio.searchIn", { source: finder.info?.name ?? "" })} aria-label={t("sounds.search")} spellcheck="false" />
    {#if query}<button aria-label={t("action.clear")} onclick={() => ((query = ""), typed())}><Icon name="close" size={15} /></button>{/if}
  </label>

  {#if place === "mine"}
    {#if app.collections.length}
      <div class="shelves">
        {#each [{ id: "all", name: t("sounds.all"), emoji: null }, { id: "favorites", name: t("sounds.favorites"), emoji: null }, ...app.collections] as item (item.id)}
          <button aria-pressed={shelf === item.id} onclick={() => (shelf = item.id)} dir="auto">{item.emoji ?? ""} {item.name}</button>
        {/each}
      </div>
    {/if}
    <div class="list">
      {#each shown as sound (sound.id)}
        {const playing = $derived(app.playingBySound.has(sound.id))}
        <div
          class="item"
          role="group"
          aria-label={sound.title}
          onpointerdown={(event) =>
            grab(event, { title: sound.title, color: soundColor(sound), duration: sound.duration, add: (to) => add(sound, to), files: () => call("share_files", { ids: [sound.id] }) })}
          ondblclick={() => add(sound)}
        >
          <button data-still class={["cover", { playing }]} style:background={soundColor(sound)} aria-label={t("sound.play", { title: sound.title })} onclick={() => listen(sound)}>
            <span>{#if sound.emoji && !playing}{sound.emoji}{:else}<Icon name={playing ? "stop" : "play"} size={16} />{/if}</span>
            {#if sound.emoji && !playing}<em><Icon name="play" size={16} /></em>{/if}
          </button>
          <div class="grow">
            <strong class="clip" dir="auto">{sound.title}</strong>
            <span class="dim num">{clock(sound.duration)}</span>
          </div>
          <button data-still class="plus" aria-label={t("studio.addNamed", { title: sound.title })} title={t("studio.addHere")} disabled={adding === sound.id} onclick={() => add(sound)}><Icon name={adding === sound.id ? "reset" : "plus"} size={17} /></button>
        </div>
      {:else}
        <p class="none dim">{app.sounds.length ? t("empty.search", { query }) : t("studio.noSounds")}</p>
      {/each}
    </div>
  {:else}
    <div class="list">
      {#if finder.failure?.kind === "needsTools"}
        <ToolsCard onready={() => finder.load()} />
      {:else if finder.failure}
        <p class="none dim">{describe(finder.failure)}</p>
        <button class="btn small" onclick={() => finder.load()}><Icon name="reset" size={16} />{t("action.retry")}</button>
      {:else if !finder.loading && !finder.hits.length}
        <p class="none dim">{finder.asked ? t("discover.nothing", { query: finder.asked }) : t("discover.start", { source: finder.info?.name ?? "" })}</p>
      {/if}
      {#each finder.hits as hit (keyOf(hit))}
        {const state = $derived(finder.busy[keyOf(hit)])}
        <div
          class="item"
          role="group"
          aria-label={hit.title}
          onpointerdown={(event) => grab(event, { title: hit.title, color: PALETTE[hashColor(hit.title)], duration: hit.duration, add: (to) => addHit(hit, to) })}
          ondblclick={() => addHit(hit)}
        >
          <button data-still class="cover" style:background-color={PALETTE[hashColor(hit.title)]} style:background-image={hit.thumbnail ? `url("${encodeURI(hit.thumbnail)}")` : undefined} aria-label={t("discover.tryOnce", { title: hit.title })} onclick={() => tryOut(hit)}>
            <span class={{ photo: hit.thumbnail, spin: state === "try" }}><Icon name={state === "try" ? "reset" : "play"} size={16} /></span>
          </button>
          <div class="grow">
            <strong class="clip" dir="auto">{hit.title}</strong>
            <span class="dim num clip">{[hit.duration ? clock(hit.duration) : null, hit.author].filter(Boolean).join("  ·  ") || finder.info?.name}</span>
          </div>
          <button data-still class="plus" aria-label={t("studio.addNamed", { title: hit.title })} title={t("studio.addHere")} disabled={!!state && state !== "done"} onclick={() => addHit(hit)}>
            <span class={{ spin: state === "add" }}><Icon name={state === "add" ? "reset" : "plus"} size={17} /></span>
          </button>
        </div>
      {/each}
      {#if finder.loading}{#each { length: finder.hits.length ? 2 : 9 } as _, at (at)}<div class="ghost" style:--at={at}></div>{/each}{/if}
      {#if finder.next && !finder.failure}{#key finder.hits.length}<div {@attach finder.more} style:height="1px"></div>{/key}{/if}
    </div>
  {/if}
</div>

<style>
  .library {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
  }
  .places {
    display: flex;
    justify-content: space-between;
    padding: 0 10px;
  }
  .places button {
    display: grid;
    place-items: center;
    flex: 0 1 34px;
    height: 34px;
    border-radius: 11px;
    transition: background 0.12s;
  }
  .places button:hover {
    background: var(--raised);
  }
  .places button[aria-selected="true"] {
    background: var(--hover);
    box-shadow: inset 0 0 0 2px var(--text);
  }
  .find {
    display: flex;
    align-items: center;
    gap: 9px;
    height: 36px;
    margin: 0 12px;
    padding: 0 11px;
    border-radius: 11px;
    background: var(--raised);
    color: var(--dim);
  }
  .find:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: none;
    background: none;
    color: var(--text);
    user-select: text;
  }
  .find input::placeholder {
    color: var(--faint);
  }
  .shelves {
    display: flex;
    flex: none;
    gap: 4px;
    padding: 0 12px 2px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .shelves button {
    flex: none;
    max-width: 170px;
    height: 28px;
    padding: 0 10px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 580;
    color: var(--dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre;
  }
  .shelves button:hover {
    background: var(--raised);
    color: var(--text);
  }
  .shelves button[aria-pressed="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 8px 12px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 50px;
    padding: 0 6px;
    border-radius: 12px;
    content-visibility: auto;
    contain-intrinsic-size: auto 50px;
    touch-action: none;
  }
  .item:hover {
    background: var(--raised);
  }
  .cover {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 11px;
    background-position: center;
    background-size: cover;
    color: var(--ink);
    font-size: 19px;
  }
  .cover span,
  .cover em {
    display: grid;
    place-items: center;
  }
  .cover em {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: inherit;
    opacity: 0;
  }
  .cover:hover em,
  .cover:focus-visible em {
    opacity: 1;
  }
  .photo {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
  }
  .item strong {
    display: block;
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.3;
  }
  .item .grow span {
    display: block;
    font-size: 12px;
  }
  .plus {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: 10px;
    color: var(--dim);
  }
  .item:hover .plus {
    background: var(--hover);
    color: var(--text);
  }
  .item .plus:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .plus:disabled :global(svg) {
    animation: spin 0.9s linear infinite reverse;
  }
  .spin {
    animation: spin 0.9s linear infinite reverse;
  }
  .none {
    padding: 22px 10px;
    text-align: center;
  }
  .ghost {
    height: 42px;
    margin: 4px 6px;
    border-radius: 12px;
    background: var(--raised);
    animation: fade 0.8s ease-in-out infinite alternate;
    animation-delay: calc(var(--at) * 70ms);
  }
</style>
