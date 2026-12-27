<script lang="ts">
  import { onMount } from "svelte";
  import type { AppError, Draft, SoundHit, SourceId, SourceInfo } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, t } from "../lib/i18n.svelte";
  import { PALETTE, hashColor } from "../lib/palette";
  import { app, attempt, describe, toast } from "../lib/state.svelte";
  import Icon from "../components/Icon.svelte";
  import ToolsCard from "../components/ToolsCard.svelte";

  const COLORS: Record<SourceId, number> = {
    youtube: 0, soundcloud: 1, myinstants: 2, voicemod: 6, youtubemusic: 9, deezer: 7, link: 3,
  };

  let sources = $state.raw<SourceInfo[]>([]);
  let source = $state<SourceId>("myinstants");
  let query = $state("");
  /** What the results on screen answer: a search, or "" for what is popular. */
  let asked = $state("");
  let hits = $state.raw<SoundHit[]>([]);
  let next = $state<number | null>(null);
  let loading = $state(false);
  let failure = $state<AppError | null>(null);
  let resolving = $state(false);
  let busy = $state<Record<string, "try" | "edit" | "add" | "done">>({});
  let request = 0;
  /** Sounds that were tried out, so that adding one does not download it again. */
  const tried = new Map<string, Draft>();

  const info = $derived(sources.find((item) => item.id === source));
  const isLink = $derived(/^(https?:\/\/|www\.)\S+$/i.test(query.trim()) || /^[\w-]+\.(com|be|link)\/\S+$/i.test(query.trim()));
  const owned = $derived(new Set(app.sounds.map((sound) => sound.source?.url).filter(Boolean)));
  const keyOf = (hit: SoundHit) => `${hit.source}:${hit.id}`;

  onMount(async () => {
    sources = (await attempt(call("sources"))) ?? [];
    load();
  });

  async function load(page = 1) {
    const mine = ++request;
    loading = true;
    failure = null;
    if (page === 1) hits = [];
    try {
      const found = asked
        ? await call("search", { source, query: asked, page })
        : info?.hasTrending
          ? await call("trending", { source, page })
          : { hits: [], next: null };
      if (mine !== request) return;
      const known = new Set(hits.map(keyOf));
      hits = [...hits, ...found.hits.filter((hit) => !known.has(keyOf(hit)))];
      next = found.next;
    } catch (error) {
      if (mine === request) failure = error as AppError;
    } finally {
      if (mine === request) loading = false;
    }
  }

  let timer: ReturnType<typeof setTimeout>;
  function typed() {
    clearTimeout(timer);
    if (isLink) return;
    timer = setTimeout(submit, 450);
  }

  function submit() {
    clearTimeout(timer);
    if (isLink) return openLink();
    if (query.trim() === asked) return;
    asked = query.trim();
    load();
  }

  async function openLink() {
    if (resolving) return;
    resolving = true;
    const found = await attempt(orTools(call("resolve_link", { url: query.trim() }), openLink));
    resolving = false;
    if (!found) return;
    query = "";
    const only = found.tracks.length === 1 ? found.tracks[0].hit : null;
    if (found.kind === "single" && only) edit(only);
    else app.sheet = { type: "import", source: found };
  }

  /** Offers the missing download instead of only saying that there is one, and then goes on. */
  async function orTools<T>(work: Promise<T>, retry: () => void): Promise<T> {
    try {
      return await work;
    } catch (error) {
      if ((error as AppError)?.kind !== "needsTools") throw error;
      app.sheet = { type: "tools", retry };
      throw { kind: "declined" } satisfies AppError;
    }
  }

  async function fetchDraft(hit: SoundHit): Promise<Draft> {
    const known = tried.get(keyOf(hit));
    if (known) return known;
    const draft = await call("draft_from_hit", { hit });
    tried.set(keyOf(hit), draft);
    return draft;
  }

  /** The editor and the library take a draft over, so it cannot be used again. */
  async function takeDraft(hit: SoundHit): Promise<Draft> {
    const draft = await fetchDraft(hit);
    tried.delete(keyOf(hit));
    return draft;
  }

  async function run(hit: SoundHit, step: "try" | "edit" | "add", work: () => Promise<unknown>) {
    const key = keyOf(hit);
    if (busy[key] && busy[key] !== "done") return;
    busy[key] = step;
    const again = () => void run(hit, step, work);
    const result = await attempt(orTools(work().then(() => true), again));
    if (result && step === "add") busy[key] = "done";
    else delete busy[key];
  }

  const tryOnce = (hit: SoundHit) =>
    run(hit, "try", async () => {
      const draft = await fetchDraft(hit);
      await call("play_draft", { id: draft.id, toOthers: app.settings.route !== "off" });
    });

  const edit = (hit: SoundHit) =>
    run(hit, "edit", async () => {
      app.sheet = { type: "draft", draft: await takeDraft(hit) };
    });

  const add = (hit: SoundHit) =>
    run(hit, "add", async () => {
      const { id } = await takeDraft(hit);
      const sound = await call("add_draft", { id, options: {} });
      toast(t("sounds.added", { title: sound.title }));
    });

  /** Loads the next page when the end of the list scrolls into view. */
  function more(node: HTMLElement) {
    const watcher = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting && next && !loading) load(next);
    });
    watcher.observe(node);
    return () => watcher.disconnect();
  }

  const SERVICES = ["Spotify", "YouTube", "Apple Music", "SoundCloud", "Deezer", "Tidal"];
</script>

<div class="page">
  <div class="hero">
    <label class={["find", { link: isLink }]}>
      <Icon name={isLink ? "link" : "search"} size={22} />
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={query} oninput={typed} onkeydown={(event) => event.key === "Enter" && submit()} placeholder={t("discover.placeholder")} aria-label={t("discover.placeholder")} spellcheck="false" autofocus />
      {#if isLink}
        <button class="btn main small" disabled={resolving} onclick={openLink}>{resolving ? t("discover.opening") : t("discover.openLink")}</button>
      {:else if query}
        <button class="btn icon small bare" aria-label={t("action.clear")} onclick={() => ((query = ""), submit())}><Icon name="close" /></button>
      {/if}
    </label>
    <p class="dim small-text">{t("discover.services", { list: SERVICES.join(", ") })}</p>
  </div>

  <div class="sources" role="tablist" aria-label={t("discover.sources")}>
    {#each sources as item (item.id)}
      <button
        class="chip"
        role="tab"
        aria-selected={source === item.id}
        onclick={() => {
          source = item.id;
          load();
        }}><i style:background={PALETTE[COLORS[item.id]]}></i>{item.name}</button
      >
    {/each}
  </div>

  <div class="results">
    {#if !asked && hits.length}<h2>{t("discover.popular", { source: info?.name ?? "" })}</h2>{/if}

    {#if failure?.kind === "needsTools"}
      <ToolsCard onready={() => load()} />
    {:else if failure}
      <div class="message">
        <h2>{describe(failure)}</h2>
        <p class="dim">{t("discover.failedHint")}</p>
        <button class="btn" onclick={() => load()}><Icon name="reset" />{t("action.retry")}</button>
      </div>
    {:else if !loading && !hits.length}
      <div class="message">
        <h2>{asked ? t("discover.nothing", { query: asked }) : t("discover.start", { source: info?.name ?? "" })}</h2>
        <p class="dim">{asked ? t("discover.nothingHint") : t("discover.startHint")}</p>
      </div>
    {/if}

    <div class="list">
      {#each hits as hit (keyOf(hit))}
        {const state = $derived(busy[keyOf(hit)])}
        {const have = $derived(state === "done" || owned.has(hit.pageUrl))}
        <article>
          <button class={["cover", { loading: state === "try" }]} aria-label={t("discover.tryOnce", { title: hit.title })} onclick={() => tryOnce(hit)} style:background-color={PALETTE[hashColor(hit.title)]} style:background-image={hit.thumbnail ? `url("${encodeURI(hit.thumbnail)}")` : undefined}>
            <span class={{ photo: hit.thumbnail }}><Icon name={state === "try" ? "reset" : "play"} size={20} /></span>
          </button>
          <div class="grow">
            <strong class="clip" dir="auto">{hit.title}</strong>
            <span class="dim small-text clip num">
              {[hit.duration ? clock(hit.duration) : null, hit.author, hit.license].filter(Boolean).join("  ·  ") || info?.name}
            </span>
          </div>
          <button class="btn icon small bare" aria-label={t("discover.edit")} title={t("discover.edit")} disabled={!!state && state !== "done"} onclick={() => edit(hit)}>
            <Icon name="scissors" />
          </button>
          <button class={["btn icon small add", { have }]} aria-label={have ? t("discover.added") : t("discover.add")} title={have ? t("discover.added") : t("discover.add")} disabled={!!state || have} onclick={() => add(hit)}>
            <span class={{ spin: state === "add" }}><Icon name={have ? "check" : state === "add" ? "reset" : "plus"} /></span>
          </button>
        </article>
      {/each}
      {#if loading}
        {#each { length: hits.length ? 3 : 14 } as _, at (at)}<div class="ghost" style:--at={at}></div>{/each}
      {/if}
    </div>
    {#if next && !failure}{#key hits.length}<div {@attach more} style:height="1px"></div>{/key}{/if}
  </div>
</div>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .hero {
    padding: 10px 24px 14px;
  }
  .hero p {
    margin: 9px 0 0 20px;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 14px;
    height: 60px;
    padding: 0 14px 0 20px;
    border-radius: 20px;
    background: var(--pane);
    color: var(--dim);
  }
  .find:focus-within {
    background: var(--raised);
  }
  .find.link {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .find input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    background: none;
    outline: none;
    color: var(--text);
    font-size: 19px;
    font-weight: 560;
    letter-spacing: -0.012em;
    user-select: text;
  }
  .find input::placeholder {
    color: var(--dim);
  }
  .sources {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 0 20px 8px;
  }
  .sources i {
    width: 10px;
    height: 10px;
    border-radius: 4px;
  }
  .results {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 8px 24px 24px;
  }
  .results > h2 {
    margin-bottom: 12px;
  }
  .list {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(360px, 1fr));
    gap: 8px;
  }
  article {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 68px;
    padding: 0 12px 0 8px;
    border-radius: 17px;
    background: var(--pane);
    content-visibility: auto;
    contain-intrinsic-size: 360px 68px;
  }
  article:hover {
    background: var(--raised);
  }
  article .grow {
    margin-inline-start: 8px;
  }
  article strong,
  article .grow span {
    display: block;
  }
  article strong {
    font-weight: 620;
  }
  .cover {
    flex: none;
    width: 52px;
    height: 52px;
    border-radius: 13px;
    background-size: cover;
    background-position: center;
    color: var(--ink);
    transition: transform 0.14s var(--ease);
  }
  .cover:hover {
    transform: scale(1.06);
  }
  .cover span {
    display: grid;
    place-items: center;
    height: 100%;
    border-radius: inherit;
  }
  .cover .photo {
    background: rgb(0 0 0 / 0.42);
    color: #fff;
  }
  .loading :global(svg),
  .spin {
    animation: spin 0.8s linear infinite;
  }
  .spin {
    display: block;
  }
  .add {
    background: var(--hover);
  }
  .add:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .have {
    color: var(--good);
    opacity: 1 !important;
    background: none;
  }
  .ghost {
    height: 68px;
    border-radius: 17px;
    background: var(--pane);
    animation: fade 0.7s ease-in-out calc(var(--at) * 50ms) infinite alternate;
  }
  .message {
    display: grid;
    justify-items: start;
    gap: 8px;
    padding: 30px 4px;
  }
  .message .btn {
    margin-top: 8px;
  }
</style>
