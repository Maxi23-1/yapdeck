<script lang="ts">
  // Two to four songs go in, and one comes out. What is here depends on how things stand: choosing,
  // waiting, or listening to what was made.
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import Yapper from "../components/Yapper.svelte";
  import { call } from "../lib/bridge";
  import { number, t, type Key } from "../lib/i18n.svelte";
  import type { Side } from "./api";
  import { COLORS, decks } from "./decks.svelte";
  import { MOST, guess, made, make, mash, out, recall, stopMaking } from "./maker.svelte";
  import MashupResult from "./MashupResult.svelte";
  import MashupSetup from "./MashupSetup.svelte";
  import { news } from "./news.svelte";
  import { SINGERS } from "./presets";
  import { installStems, stems } from "./split.svelte";
  import { leftOver } from "./time";

  const songs = $derived(mash.songs.map((id) => decks.byId.get(id)));
  /** Two empty places at first, and later one more for as long as there is room. */
  const places = $derived(Math.min(MOST, Math.max(2, songs.length + (songs.length >= 2 ? 1 : 0))));
  const result = $derived(made());
  const making = $derived(news.state.making);
  /** Another version of the same songs. The one that is there can be heard until it is ready. */
  const again = $derived(!!making && !!result && making.songs.join() === result.songs.join());
  const singing = $derived.by(() => {
    const { mashup } = decks.state;
    if (!result || !mashup?.playing) return [];
    const now = (stretch: { from: number; to: number }) => mashup.at >= stretch.from && mashup.at < stretch.to;
    const voice = result.parts.find(now)?.turns.find(now)?.voice ?? null;
    return voice === null ? [] : [voice];
  });
  const mouth = (place: number) => (singing.includes(place) ? 0.45 + 0.4 * Math.sin((decks.state.mashup?.at ?? 0) * 11) : making ? 0.25 : 0);

  onMount(recall);
  $effect(recall);
  $effect(() => void guess([...mash.songs], mash.preset, mash.choices.seconds));

  async function getSplitter() {
    await installStems();
    if (await call("dj_stems_ready").catch(() => false)) make(true);
  }
</script>

<section class="mash" aria-label={t("dj.mashup")}>
  <div class="slots" dir="ltr" data-tour="mashup.songs">
    {#each { length: places } as _, place (place)}
      {const song = $derived(songs[place])}
      <div class={["slot", { filled: song, more: !song && place >= 2, over: decks.dragged?.over === place }]} data-deck={place} style:--color={COLORS[place]}>
        {#if song}
          <span class={["face", { dances: making, sings: singing.includes(place) }]} style:--turn={place}><Yapper look={SINGERS[place]} color={COLORS[place]} open={mouth(place)} lively /></span>
          <div class="grow">
            <strong class="clip" dir="auto">{song.title}</strong>
            <span class="clip" dir="auto">{song.bpm ? `${number(song.bpm)} BPM` : ""}{#if song.artist}<small>{song.bpm ? "  ·  " : ""}{song.artist}</small>{/if}</span>
          </div>
          <button aria-label={t("dj.mash.takeOut", { title: song.title })} title={t("dj.mash.takeOut", { title: song.title })} onclick={() => out(song.id)}><Icon name="close" /></button>
        {:else}
          <Icon name="plus" size={place < 2 ? 24 : 20} />
          <p>{t(place < 2 ? "dj.mash.pick" : "dj.mash.another")}</p>
        {/if}
      </div>
    {/each}
  </div>

  {#if mash.asking}
    <div class="stage centered">
      <p>{t("dj.mash.noSplit")}</p>
      <div class="row">
        <button class="btn main" disabled={stems.progress !== null} onclick={getSplitter}><Icon name="download" />{stems.progress === null ? t("dj.mash.getSplit") : `${number(stems.progress * 100)}%`}</button>
        <button class="btn" disabled={stems.progress !== null} onclick={() => make(false)}>{t("dj.mash.without")}</button>
      </div>
    </div>
  {:else if making && !again}
    <div class="stage centered">
      <h1 class="num" role="timer">{leftOver(news.left)}</h1>
      <div class="progress" role="progressbar" aria-label={t(`dj.mash.step.${making.step}` as Key)} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(news.done * 100)}>
        <div style:width="{news.done * 100}%">{#each making.songs as id, place (id)}<i style:background={COLORS[place as Side]}></i>{/each}</div>
      </div>
      <p aria-live="polite">{t(`dj.mash.step.${making.step}` as Key)}</p>
      <div class="row">
        <span class="dim small-text">{t("dj.mash.leave")}</span>
        <button class="btn small" onclick={stopMaking}><Icon name="close" size={16} />{t("action.cancel")}</button>
      </div>
    </div>
  {:else if result && !mash.changing}
    <MashupResult mashup={result} />
  {:else}
    <MashupSetup />
  {/if}
</section>

<style>
  .mash {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: none;
  }
  .slots {
    display: flex;
    gap: 6px;
  }
  .slot {
    container: slot / inline-size;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 1 1 0;
    gap: 12px;
    height: clamp(76px, 12vh, 132px);
    min-width: 0;
    padding: 0 12px 0 14px;
    border-radius: 10px;
    background: var(--pane);
    color: var(--dim);
    transition: flex-grow 0.3s var(--ease), background 0.2s;
  }
  .slot:first-child {
    border-radius: 24px 10px 10px 24px;
  }
  .slot:last-child {
    border-radius: 10px 24px 24px 10px;
  }
  .slot p {
    font-weight: 560;
    line-height: 18px;
  }
  .more {
    flex: 0 1 132px;
    gap: 8px;
  }
  .more p {
    font-size: 13px;
    line-height: 16px;
  }
  .filled {
    background: var(--color);
    color: var(--ink);
    animation: arrive 0.32s var(--ease);
  }
  @keyframes arrive {
    from {
      transform: scale(0.94);
    }
  }
  .over {
    box-shadow: inset 0 0 0 4px var(--color);
  }
  .filled.over {
    box-shadow: inset 0 0 0 4px #fff;
  }
  .slot strong,
  .slot .grow span {
    display: block;
  }
  .slot strong {
    font-size: clamp(18px, 2.2vh, 26px);
    font-weight: 740;
    letter-spacing: -0.015em;
    line-height: 1.28;
  }
  .slot .grow span {
    font-size: clamp(13px, 1.5vh, 16px);
    font-weight: 580;
  }
  small {
    font: inherit;
    white-space: pre;
  }
  .face {
    flex: none;
    width: clamp(48px, 8.4vh, 96px);
    aspect-ratio: 1;
  }
  .sings {
    animation: bob 0.24s ease-in-out infinite alternate;
  }
  .dances {
    animation: bob 0.42s ease-in-out calc(var(--turn) * -0.17s) infinite alternate;
  }
  @keyframes bob {
    from {
      transform: translateY(3px) rotate(-5deg);
    }
    to {
      transform: translateY(-4px) rotate(5deg);
    }
  }
  .slot button {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: 10px;
  }
  .slot button:hover {
    background: rgb(0 0 0 / 0.12);
  }
  .stage {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 14px;
    min-height: 236px;
    padding: 18px 20px;
    border-radius: 24px;
    background: var(--pane);
  }
  .centered {
    align-items: center;
    text-align: center;
  }
  .centered p {
    max-width: 480px;
    font-size: 15px;
    font-weight: 560;
  }
  .centered h1 {
    font-size: 32px;
  }
  .progress {
    width: min(560px, 100%);
    height: 16px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .progress div {
    display: flex;
    min-width: 16px;
    height: 100%;
    border-radius: 9px;
    overflow: hidden;
    transition: width 0.6s linear;
  }
  .progress i {
    flex: 1;
  }
  .row {
    flex-wrap: wrap;
    justify-content: center;
  }
  @media (max-width: 900px) {
    .slot {
      gap: 6px;
      padding: 0 6px 0 8px;
    }
    .slots:has(.slot:nth-child(3)) .slot p {
      font-size: 12.5px;
      line-height: 15px;
    }
    .more {
      flex-basis: 96px;
      flex-direction: column;
      gap: 3px;
      text-align: center;
    }
  }
  /* Four side by side in a small window: the whole name matters more than who sings it. */
  @container slot (max-width: 240px) {
    .face {
      width: 36px;
    }
    .slot button {
      width: 26px;
    }
    .slot strong {
      display: -webkit-box;
      -webkit-line-clamp: 2;
      line-clamp: 2;
      -webkit-box-orient: vertical;
      font-size: 14.5px;
      line-height: 17px;
      white-space: normal;
    }
    small {
      display: none;
    }
  }
</style>
