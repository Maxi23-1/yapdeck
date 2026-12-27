<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import Icon from "./Icon.svelte";

  let {
    value,
    auto = false,
    onchange,
  }: {
    /** Undefined when several things have different colours. */
    value: number | null | undefined;
    /** Offers "same as the collection". */
    auto?: boolean;
    onchange: (color: number | null) => void;
  } = $props();
</script>

<div role="radiogroup" style:--columns={auto ? 7 : 6} aria-label={t("sound.color")}>
  {#if auto}
    <button role="radio" aria-checked={value === null} aria-label={t("sound.autoColor")} title={t("sound.autoColor")} class="auto" onclick={() => onchange(null)}>
      A
    </button>
  {/if}
  {#each PALETTE as color, index (color)}
    <button role="radio" aria-checked={value === index} aria-label={t("sound.colorNumber", { number: index + 1 })} style:background={color} onclick={() => onchange(index)}>
      {#if value === index}<Icon name="check" size={16} />{/if}
    </button>
  {/each}
</div>

<style>
  div {
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, 30px));
    gap: 7px;
  }
  button {
    display: grid;
    place-items: center;
    aspect-ratio: 1;
    border-radius: 10px;
    color: var(--ink);
    transition: transform 0.14s var(--ease);
  }
  button:hover {
    transform: scale(1.1);
  }
  .auto {
    background: var(--raised);
    color: var(--dim);
    font-weight: 700;
  }
  .auto[aria-checked="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
</style>
