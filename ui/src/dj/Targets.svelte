<script lang="ts">
  // Places to drop a song that is being dragged, for when the decks are out of sight.
  import { t } from "../lib/i18n.svelte";
  import type { Side } from "./api";
  import { COLORS, decks } from "./decks.svelte";
  import { MOST, mash } from "./maker.svelte";
  import { LETTERS } from "./rules";

  const isHidden = () =>
    [...document.querySelectorAll<HTMLElement>("section[data-deck], .slot[data-deck]")].some((node) => {
      const box = node.getBoundingClientRect();
      return !box.height || box.top < 40 || box.top + Math.min(90, box.height) > innerHeight;
    });
  const needed = isHidden();
  const places = $derived<Side[]>(decks.mashing ? ([0, 1, 2, 3] as Side[]).slice(0, Math.min(MOST, mash.songs.length + 1)) : [...decks.sides]);
</script>

{#if needed}
  <div class="targets" dir="ltr">
    {#each places as side (side)}
      <div class={{ over: decks.dragged?.over === side }} data-deck={side} style:--color={COLORS[side]}>
        <b>{decks.mashing ? side + 1 : LETTERS[side]}</b><span class="clip">{decks.mashing ? (decks.byId.get(mash.songs[side])?.title ?? t("dj.mash.newPlace")) : (decks.on[side]?.title ?? t("dj.empty"))}</span>
      </div>
    {/each}
  </div>
{/if}

<style>
  .targets {
    position: fixed;
    inset: 62px 12px auto;
    z-index: 80;
    display: flex;
    gap: 8px;
    padding: 8px;
    border-radius: 24px;
    background: var(--pane);
    box-shadow: var(--shadow), 0 0 0 1px var(--line);
    animation: rise 0.18s var(--ease);
  }
  .targets > div {
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 1;
    gap: 10px;
    min-width: 0;
    height: 74px;
    padding: 0 12px;
    border-radius: 17px;
    background: color-mix(in srgb, var(--color) 30%, var(--raised));
    font-weight: 620;
    transition: background 0.12s, transform 0.12s var(--ease);
  }
  .targets > .over {
    background: var(--color);
    color: var(--ink);
    transform: scale(1.03);
  }
  b {
    font-size: 24px;
    font-weight: 780;
  }
</style>
