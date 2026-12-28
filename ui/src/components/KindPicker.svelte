<script lang="ts">
  // What a collection and a playlist are for, side by side, on top of the dialogs that make one.
  import type { Id } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { app } from "../lib/state.svelte";

  let { kind, color, adding }: { kind: "collection" | "playlist"; color: number; adding: Id[] } = $props();

  const KINDS = ["collection", "playlist"] as const;

  function pick(other: (typeof KINDS)[number]) {
    if (other === "collection") app.sheet = { type: other, collection: null, adding };
    else app.sheet = { type: other, playlist: null, adding };
  }
</script>

<div class="kinds" role="group" aria-label={t("kind.label")} style:--color={PALETTE[color % PALETTE.length]}>
  {#each KINDS as item (item)}
    <button aria-pressed={item === kind} onclick={() => item !== kind && pick(item)}>
      <span class="picture {item}" aria-hidden="true">
        {#each { length: 4 }, at (at)}<i style:--at={at}>{#if item === "playlist"}{at + 1}{/if}</i>{/each}
      </span>
      <strong>{t(`kind.${item}`)}</strong>
      <span class="about">{t(`kind.${item}About`)}</span>
    </button>
  {/each}
</div>

<style>
  .kinds {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  button {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 14px 16px 16px;
    border-radius: 18px;
    background: var(--raised);
    text-align: start;
    transition: background 0.16s;
  }
  button:hover {
    background: var(--hover);
  }
  button[aria-pressed="true"] {
    background: var(--color);
    color: var(--ink);
    cursor: default;
  }
  strong {
    font-size: 16px;
    font-weight: 740;
  }
  .about {
    font-size: 13.5px;
    line-height: 19px;
    font-weight: 520;
    text-wrap: pretty;
  }
  .picture {
    display: grid;
    align-content: center;
    gap: 5px;
    height: 54px;
    margin-bottom: 8px;
  }
  i {
    border-radius: 8px;
    background: color-mix(in srgb, currentColor, transparent 72%);
    font: 740 12px/24px Onest, sans-serif;
    text-align: center;
  }
  .collection {
    grid-template-columns: repeat(2, 38px);
    grid-auto-rows: 24px;
  }
  /* One after the other, over and over, for the one that is chosen. */
  .playlist {
    grid-template-columns: repeat(4, 27px);
    grid-auto-rows: 27px;
  }
  .playlist i {
    line-height: 27px;
    font-variant-numeric: tabular-nums;
  }
  [aria-pressed="true"] .playlist i {
    animation: turn 3.2s calc(var(--at) * 0.8s) infinite;
  }
  @keyframes turn {
    0%,
    24% {
      background: var(--ink);
      color: var(--color);
      transform: translateY(-4px);
    }
    30%,
    100% {
      transform: none;
    }
  }
  :global([data-motion="off"]) .playlist i {
    animation: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .playlist i {
      animation: none !important;
    }
  }
</style>
