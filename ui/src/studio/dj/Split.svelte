<script lang="ts">
  // Takes songs apart, each part on a track of its own.
  import { percent } from "../../dj/time";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../../components/Icon.svelte";
  import { dj } from "./dj.svelte";
  import type { Song } from "./songs";
  import Stems from "./Stems.svelte";

  /** Each recording once, however many pieces of it there are. */
  const songs = $derived.by(() => {
    const byMedia = new Map<string, Song>();
    for (const song of dj.whole) {
      const known = byMedia.get(song.media);
      byMedia.set(song.media, known ? { ...known, ids: [...known.ids, ...song.ids], hasParts: known.hasParts && song.hasParts } : song);
    }
    return [...byMedia.values()];
  });
</script>

{#if dj.asking}
  <Stems about={t("dj.stemsSize")} other={t("action.cancel")} onget={() => dj.fetch()} onother={() => (dj.asking = null)} />
{:else if !songs.length}
  <div class="nothing"><Icon name="tracks" size={38} /><p>{t("studio.dj.splitNothing")}</p></div>
{:else}
  <p class="about">{t("studio.dj.splitAbout")}</p>
  <ul>
    {#each songs as song (song.media)}
      {const busy = $derived(dj.splitting.has(song.media))}
      {const done = $derived(dj.progress(song.media))}
      <li class={{ busy }} style:--done={percent(done)}>
        <span class="grow clip" dir="auto">{dj.title(song)}</span>
        {#if busy}
          <span class="num">{done ? percent(done) : t("studio.dj.waiting")}</span>
          <button class="btn icon small" aria-label={t("action.cancel")} title={t("action.cancel")} onclick={() => dj.cancelSplit(song.media)}><Icon name="close" size={16} /></button>
        {:else if song.hasParts}<span class="done"><Icon name="check" size={17} />{t("studio.dj.isSplit")}</span>
        {:else}<button class="btn main small" onclick={() => dj.split([song])}>{t("studio.dj.takeApart")}</button>{/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  ul {
    display: grid;
    gap: 5px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 50px;
    padding: 8px 9px 8px 14px;
    border-radius: 15px;
    background: var(--raised);
    font-size: 14px;
    font-weight: 620;
    overflow: hidden;
  }
  li > * {
    position: relative;
  }
  .busy::before {
    content: "";
    position: absolute;
    inset-block: 0;
    inset-inline-start: 0;
    width: var(--done);
    background: #82da88;
    opacity: 0.35;
    transition: width 0.6s linear;
  }
  .busy .btn {
    background: none;
  }
  .done {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-inline-end: 6px;
    color: var(--dim);
    font-size: 13px;
  }
</style>
