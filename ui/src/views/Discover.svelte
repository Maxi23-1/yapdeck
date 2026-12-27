<script lang="ts">
  import { onMount } from "svelte";
  import type { SoundHit } from "../lib/api";
  import { call } from "../lib/bridge";
  import { Finder, keyOf, orTools } from "../lib/finder.svelte";
  import { clock, t } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { PALETTE, hashColor } from "../lib/palette";
  import { addToQueue, playNext } from "../lib/queue.svelte";
  import { app, attempt, describe, toast } from "../lib/state.svelte";
  import Icon from "../components/Icon.svelte";
  import SourceIcon from "../components/SourceIcon.svelte";
  import ToolsCard from "../components/ToolsCard.svelte";

  const finder = new Finder();
  let resolving = $state(false);
  const owned = $derived(new Set(app.sounds.map((sound) => sound.source?.url).filter(Boolean)));

  onMount(() => {
    finder.start();
    return () => finder.close();
  });

  const submit = () => (finder.isLink ? openLink() : finder.submit());

  async function openLink() {
    if (resolving) return;
    resolving = true;
    const found = await attempt(orTools(call("resolve_link", { url: finder.query.trim() }), openLink));
    resolving = false;
    if (!found) return;
    finder.query = "";
    const only = found.tracks.length === 1 ? found.tracks[0].hit : null;
    if (found.kind === "single" && only) edit(only);
    else app.sheet = { type: "import", source: found };
  }

  const tryOnce = (hit: SoundHit) =>
    finder.run(hit, "try", async () => {
      const draft = await finder.draft(hit);
      await call("play_draft", { id: draft.id, toOthers: app.settings.route !== "off" });
    });

  const edit = (hit: SoundHit) =>
    finder.run(hit, "edit", async () => {
      app.sheet = { type: "draft", draft: await finder.take(hit) };
    });

  const add = (hit: SoundHit) =>
    finder.run(hit, "add", async () => {
      const { id } = await finder.take(hit);
      const sound = await call("add_draft", { id, options: {} });
      toast(t("sounds.added", { title: sound.title }));
    });

  /** Into the library first, unless it is there. */
  async function enqueue(hit: SoundHit, next: boolean) {
    const known = app.sounds.find((sound) => sound.source?.url === hit.pageUrl);
    const put = next ? playNext : addToQueue;
    if (known) return void put([known.id]);
    finder.run(hit, "add", async () => {
      const { id } = await finder.take(hit);
      const sound = await call("add_draft", { id, options: {} });
      await put([sound.id]);
    });
  }

  const hitMenu = (hit: SoundHit, have: boolean): MenuItem[] => [
    { label: t("queue.next"), icon: "playNext", run: () => enqueue(hit, true) },
    { label: t("queue.add"), icon: "queueAdd", run: () => enqueue(hit, false) },
    ...(have ? [] : [{ label: t("discover.add"), icon: "plus" as const, divided: true, run: () => add(hit) }]),
    { label: t("discover.edit"), icon: "scissors", divided: have, run: () => edit(hit) },
  ];

  const SERVICES = ["Spotify", "YouTube", "Apple Music", "SoundCloud", "Deezer", "Tidal"];
</script>

<div class="page">
  <div class="hero">
    <label data-tour="discover.find" class={["find", { link: finder.isLink }]}>
      <Icon name={finder.isLink ? "link" : "search"} size={22} />
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={finder.query} oninput={() => finder.typed()} onkeydown={(event) => event.key === "Enter" && submit()} placeholder={t("discover.placeholder")} aria-label={t("discover.placeholder")} spellcheck="false" autofocus />
      {#if finder.isLink}
        <button class="btn main small" disabled={resolving} onclick={openLink}>{resolving ? t("discover.opening") : t("discover.openLink")}</button>
      {:else if finder.query}
        <button class="btn icon small bare" aria-label={t("action.clear")} onclick={() => ((finder.query = ""), submit())}><Icon name="close" /></button>
      {/if}
    </label>
    <p class="dim small-text">{t("discover.services", { list: SERVICES.join(", ") })}</p>
  </div>

  <div class="sources" data-tour="discover.places" role="tablist" aria-label={t("discover.sources")}>
    {#each finder.sources as item (item.id)}
      <button
        class="chip"
        role="tab"
        aria-selected={finder.source === item.id}
        onclick={() => finder.choose(item.id)}><SourceIcon id={item.id} size={17} />{item.name}</button>
    {/each}
  </div>

  <div class="results">
    {#if !finder.asked && finder.hits.length}<h2>{t("discover.popular", { source: finder.info?.name ?? "" })}</h2>{/if}

    {#if finder.failure?.kind === "needsTools"}
      <ToolsCard onready={() => finder.load()} />
    {:else if finder.failure}
      <div class="message">
        <h2>{describe(finder.failure)}</h2>
        <p class="dim">{t("discover.failedHint")}</p>
        <button class="btn" onclick={() => finder.load()}><Icon name="reset" />{t("action.retry")}</button>
      </div>
    {:else if !finder.loading && !finder.hits.length}
      <div class="message">
        <h2>{finder.asked ? t("discover.nothing", { query: finder.asked }) : t("discover.start", { source: finder.info?.name ?? "" })}</h2>
        <p class="dim">{finder.asked ? t("discover.nothingHint") : t("discover.startHint")}</p>
      </div>
    {/if}

    <div class="list">
      {#each finder.hits as hit, at (keyOf(hit))}
        {const state = $derived(finder.busy[keyOf(hit)])}
        {const have = $derived(state === "done" || owned.has(hit.pageUrl))}
        <article data-tour={at === 0 ? "discover.add" : undefined} oncontextmenu={(event) => openMenu(event, () => hitMenu(hit, have), true)}>
          <button class={["cover", { loading: state === "try" }]} aria-label={t("discover.tryOnce", { title: hit.title })} onclick={() => tryOnce(hit)} style:background-color={PALETTE[hashColor(hit.title)]} style:background-image={hit.thumbnail ? `url("${encodeURI(hit.thumbnail)}")` : undefined}>
            <span class={{ photo: hit.thumbnail }}><Icon name={state === "try" ? "reset" : "play"} size={20} /></span>
          </button>
          <div class="grow">
            <strong class="clip" dir="auto">{hit.title}</strong>
            <span class="dim small-text clip num">
              {[hit.duration ? clock(hit.duration) : null, hit.author, hit.license].filter(Boolean).join("  ·  ") || finder.info?.name}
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
      {#if finder.loading}
        {#each { length: finder.hits.length ? 3 : 14 } as _, at (at)}<div class="ghost" style:--at={at}></div>{/each}
      {/if}
    </div>
    {#if finder.next && !finder.failure}{#key finder.hits.length}<div {@attach finder.more} style:height="1px"></div>{/key}{/if}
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
