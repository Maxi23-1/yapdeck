<script lang="ts">
  // Every voice that changes something, to pick one for its effects.
  import type { Id, Voice } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import { nameOf } from "../lib/voices";
  import Icon from "./Icon.svelte";
  import Yapper from "./Yapper.svelte";

  let {
    value,
    level,
    query,
    onchange,
  }: {
    /** Null for no effect at all, undefined for effects that are no voice. */
    value: Id | null | undefined;
    /** Peak right now, 0 to 1. The chosen creature sings along. */
    level: number;
    query: string;
    onchange: (voice: Voice | null) => void;
  } = $props();

  const needle = $derived(query.trim().toLowerCase());
  const voices = $derived(
    app.voices
      .filter((voice) => voice.chain.length && `${nameOf(voice)} ${voice.name}`.toLowerCase().includes(needle))
      .sort((a, b) => Number(b.favorite) - Number(a.favorite)),
  );

  /** A voice far down is no use if nobody sees that it is on. */
  const reveal = (grid: HTMLElement) => {
    if (value) grid.querySelector('[aria-checked="true"]')?.scrollIntoView({ block: "nearest" });
  };
</script>

<div class="grid" {@attach reveal} role="radiogroup" aria-label={t("mixer.effect")}>
  {#if !needle}
    <button class="none" role="radio" aria-checked={value === null} onclick={() => onchange(null)}><strong>{t("mixer.noEffect")}</strong><span><Icon name="close" size={24} /></span></button>
  {/if}
  {#each voices as voice (voice.id)}
    <button role="radio" aria-checked={value === voice.id} style:--color={voice.color} onclick={() => onchange(voice)}>
      <strong dir="auto">{nameOf(voice)}</strong>
      <span><Yapper look={voice.look} color={voice.color} open={value === voice.id ? level * 1.6 : 0} /></span>
    </button>
  {/each}
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
    gap: 10px;
  }
  .grid button {
    position: relative;
    display: grid;
    align-content: start;
    height: 104px;
    padding: 10px 12px;
    border-radius: 16px;
    background: var(--color, var(--raised));
    color: var(--ink);
    text-align: start;
    overflow: hidden;
    content-visibility: auto;
    contain-intrinsic-size: 118px 104px;
    transition: transform 0.14s var(--ease);
  }
  .grid .none {
    color: var(--text);
  }
  .grid button:hover {
    filter: brightness(1.08);
  }
  .grid button:active {
    transform: scale(0.96);
  }
  .grid button[aria-checked="true"] {
    scroll-margin: 16px;
    box-shadow: 0 0 0 3px var(--pane), 0 0 0 6px var(--text);
    content-visibility: visible;
  }
  strong {
    display: block;
    font-size: 13px;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }
  span {
    position: absolute;
    inset-inline-end: 8px;
    bottom: -3px;
    width: 54px;
    height: 54px;
  }
  .none span {
    display: grid;
    place-items: center;
    bottom: 4px;
    color: var(--faint);
  }
</style>
