<script lang="ts">
  // Picking a voice whose effects a program goes through. It stays open, to try one after another.
  import type { Id, Voice } from "../lib/api";
  import { maybe, t } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Yapper from "./Yapper.svelte";

  let {
    name,
    value,
    level,
    onchange,
    onclose,
  }: {
    /** Of the program. */
    name: string;
    value: Id | null;
    /** Peak right now, 0 to 1. The chosen creature sings along. */
    level: number;
    onchange: (voice: Id | null) => void;
    onclose: () => void;
  } = $props();

  let query = $state("");
  const nameOf = (voice: Voice) => (voice.custom ? voice.name : maybe(`voice.${voice.id}`, voice.name));
  const voices = $derived(
    app.voices
      .filter((voice) => voice.chain.length && `${nameOf(voice)} ${voice.name}`.toLowerCase().includes(query.trim().toLowerCase()))
      .sort((a, b) => Number(b.favorite) - Number(a.favorite)),
  );
</script>

<Modal title={t("mixer.effectFor", { name })} width={720} tall {onclose}>
  <div class="top">
    <input class="field" placeholder={t("voices.search")} aria-label={t("voices.search")} spellcheck="false" bind:value={query} />
    <p class="dim small-text">{t("mixer.effectAbout")}</p>
  </div>
  <div class="grid" role="radiogroup" aria-label={t("mixer.effect")}>
    {#if !query.trim()}
      <button class="none" role="radio" aria-checked={value === null} onclick={() => onchange(null)}><strong>{t("mixer.noEffect")}</strong><span><Icon name="close" size={24} /></span></button>
    {/if}
    {#each voices as voice (voice.id)}
      <button role="radio" aria-checked={value === voice.id} style:--color={voice.color} onclick={() => onchange(voice.id)}>
        <strong dir="auto">{nameOf(voice)}</strong>
        <span><Yapper look={voice.look} color={voice.color} open={value === voice.id ? level * 1.6 : 0} /></span>
      </button>
    {/each}
  </div>
</Modal>

<style>
  .top {
    position: sticky;
    top: -4px;
    z-index: 1;
    display: grid;
    gap: 8px;
    margin-top: -4px;
    padding: 4px 0 14px;
    background: var(--pane);
  }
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
