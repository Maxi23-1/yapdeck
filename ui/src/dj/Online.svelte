<script lang="ts">
  // Songs from the internet, straight to the decks.
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";
  import SourceIcon from "../components/SourceIcon.svelte";
  import ToolsCard from "../components/ToolsCard.svelte";
  import type { LinkImport, SoundHit, SourceId } from "../lib/api";
  import { call } from "../lib/bridge";
  import { Finder, keyOf, orTools } from "../lib/finder.svelte";
  import { clock, t, tn } from "../lib/i18n.svelte";
  import { PALETTE, hashColor } from "../lib/palette";
  import { app, attempt, describe, stopSound, toast } from "../lib/state.svelte";
  import { added, decks, load } from "./decks.svelte";
  import { put } from "./maker.svelte";
  import { freeSide } from "./rules";

  let { onclose }: { onclose: () => void } = $props();

  /** Those that are about songs. */
  const MUSIC: SourceId[] = ["youtubemusic", "spotify", "deezer", "tidal", "youtube", "tiktok", "soundcloud"];
  const finder = new Finder();
  let resolving = $state(false);
  const owned = $derived(new Set(decks.songs.map((song) => song.source?.url).filter(Boolean)));
  const places = $derived(finder.sources.filter((source) => MUSIC.includes(source.id)));

  onMount(() => {
    finder.source = MUSIC[0];
    void finder.start();
    return () => {
      wanted = null;
      finder.close({ silence: true });
    };
  });

  /** The result that is heard right now, only in the headphones. */
  const heard = $derived(finder.hits.find((hit) => app.playingBySound.has(finder.tried(hit)?.id ?? "")));
  /** The one that was asked for last. Whatever arrives after it is not played any more. */
  let wanted: SoundHit | null = null;

  function hush() {
    wanted = null;
    const id = heard && finder.tried(heard)?.id;
    if (id) stopSound(id);
  }

  function listen(hit: SoundHit) {
    const isOn = hit === heard || (hit === wanted && !!finder.busy[keyOf(hit)]);
    hush();
    if (isOn) return;
    wanted = hit;
    void finder.run(hit, "try", async () => {
      const { id } = await finder.draft(hit);
      if (wanted === hit) await call("play_draft", { id, toOthers: false });
    });
  }

  const get = (hit: SoundHit, then?: (id: string) => void) =>
    finder.run(hit, "add", async () => {
      // What was listened to is here already.
      if (hit === heard) hush();
      const song = finder.tried(hit) ? await call("dj_add_draft", { id: (await finder.take(hit)).id }) : await call("dj_add_hit", { hit });
      added([song]);
      then?.(song.id);
    });

  /** Some services only say what a song is called. It is found by that, the way their search results are. */
  const byName = ({ title, artist, duration, thumbnail }: LinkImport["tracks"][number], pageUrl: string): SoundHit =>
    ({ source: "spotify", id: `${artist} - ${title}`, title, author: artist, duration, pageUrl, audioUrl: null, thumbnail, license: null });

  async function openLink() {
    if (resolving) return;
    resolving = true;
    const url = finder.query.trim();
    const found = await attempt(orTools(call("resolve_link", { url }), openLink));
    if (!found) {
      resolving = false;
      return;
    }
    const hits = found.tracks.map((track) => track.hit ?? byName(track, found.tracks.length > 1 ? "" : url));
    let count = 0;
    // One after another, so that no service takes it for an attack.
    for (const hit of hits) {
      const song = await attempt(call("dj_add_hit", { hit }));
      if (song) {
        added([song]);
        count++;
      }
    }
    resolving = false;
    finder.query = "";
    toast(count ? tn("dj.added", count) : t("dj.noneAdded"));
  }

  const submit = () => (finder.isLink ? openLink() : finder.submit());
</script>

<Modal title={t("dj.addOnline")} width={790} tall {onclose}>
  {#snippet top()}
    <label class="find">
      <Icon name={finder.isLink ? "link" : "search"} size={19} />
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={finder.query} oninput={() => finder.typed()} onkeydown={(event) => event.key === "Enter" && submit()} placeholder={t("dj.onlinePlaceholder")} aria-label={t("dj.onlinePlaceholder")} spellcheck="false" autofocus />
      {#if finder.isLink}<button class="btn main small" disabled={resolving} onclick={openLink}>{resolving ? t("discover.opening") : t("dj.add")}</button>{/if}
    </label>
    {#if places.length > 1}
      <div class="places" role="tablist" aria-label={t("discover.sources")}>
        {#each places as place (place.id)}
          <button class="chip" role="tab" aria-selected={finder.source === place.id} onclick={() => finder.choose(place.id)}><SourceIcon id={place.id} size={16} />{place.name}</button>
        {/each}
      </div>
    {/if}
  {/snippet}

  {#if finder.failure?.kind === "needsTools"}
    <ToolsCard onready={() => finder.load()} />
  {:else if finder.failure}
    <div class="message">
      <h2>{describe(finder.failure)}</h2>
      <button class="btn" onclick={() => finder.load()}><Icon name="reset" />{t("action.retry")}</button>
    </div>
  {:else if !finder.loading && !finder.hits.length}
    <div class="message"><p class="dim">{finder.asked ? t("discover.nothing", { query: finder.asked }) : t("dj.onlineStart")}</p></div>
  {/if}

  {#each finder.hits as hit (keyOf(hit))}
    {const state = $derived(finder.busy[keyOf(hit)])}
    {const have = $derived(state === "done" || owned.has(hit.pageUrl))}
    <article>
      <button
        class={["cover", { photo: hit.thumbnail, on: hit === heard }]}
        aria-label={hit === heard ? t("action.stop") : t("dj.listen", { title: hit.title })}
        title={hit === heard ? t("action.stop") : t("dj.listenFirst")}
        onclick={() => listen(hit)}
        style:background-color={PALETTE[hashColor(hit.title)]}
        style:background-image={hit.thumbnail ? `url("${encodeURI(hit.thumbnail)}")` : undefined}
      ><span class={{ spin: state === "try" }}><Icon name={state === "try" ? "reset" : hit === heard ? "stop" : "play"} size={20} /></span></button>
      <div class="grow">
        <strong class="clip" dir="auto">{hit.title}</strong>
        <span class="dim small-text clip num">{[hit.duration ? clock(hit.duration) : null, hit.author].filter(Boolean).join("  ·  ")}</span>
      </div>
      {#if !have}<button class="btn small bare" disabled={!!state} onclick={() => get(hit, (id) => (decks.mashing ? put(id) : load(freeSide(decks.state), id)))}>{t("dj.getAndLoad")}</button>{/if}
      <button class={["btn icon small", { have }]} aria-label={have ? t("discover.added") : t("dj.add")} title={have ? t("discover.added") : t("dj.add")} disabled={!!state || have} onclick={() => get(hit)}>
        <span class={{ spin: state === "add" }}><Icon name={have ? "check" : state === "add" ? "reset" : "plus"} /></span>
      </button>
    </article>
  {/each}
  {#if finder.loading}<div class="message"><span class="spin"><Icon name="reset" size={24} /></span></div>{/if}
  {#if finder.next && !finder.failure}{#key finder.hits.length}<div {@attach finder.more} style:height="1px"></div>{/key}{/if}
</Modal>

<style>
  .find {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 46px;
    padding: 0 8px 0 16px;
    border-radius: 14px;
    background: var(--raised);
    color: var(--dim);
  }
  .find:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    font-size: 15px;
    user-select: text;
  }
  .places {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding-top: 9px;
  }
  article {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 60px;
  }
  article strong,
  article .grow span {
    display: block;
  }
  article strong {
    font-weight: 600;
  }
  .cover {
    flex: none;
    width: 46px;
    height: 46px;
    border-radius: 12px;
    background-position: center;
    background-size: cover;
    color: var(--ink);
    overflow: hidden;
    transition: transform 0.14s var(--ease);
  }
  .cover:hover {
    transform: scale(1.06);
  }
  .cover > span {
    display: grid;
    place-items: center;
    height: 100%;
  }
  .photo {
    color: #fff;
    box-shadow: inset 0 0 0 46px rgb(0 0 0 / 0.42);
  }
  .on {
    outline: 2.5px solid var(--accent);
    outline-offset: 1.5px;
  }
  .have {
    opacity: 1;
    background: none;
    color: var(--good);
  }
  .message {
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 40px 0;
    text-align: center;
  }
  .spin {
    animation: spin 0.9s linear infinite;
  }
</style>
