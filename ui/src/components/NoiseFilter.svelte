<script lang="ts">
  // Which technology takes the noise out of your voice, if any.
  import { t } from "../lib/i18n.svelte";
  import { onMount } from "svelte";
  import { call } from "../lib/bridge";
  import { app, chooseNoise } from "../lib/state.svelte";

  const FILTERS = ["off", "light", "balanced", "strong"] as const;

  /** Whether the strong one still has to be downloaded. */
  let missing = $state(false);
  const progress = $derived(app.filterProgress);

  const look = () => call("has_strong_filter").then((has) => (missing = !has)).catch(() => {});
  onMount(look);
  const choose = (filter: (typeof FILTERS)[number]) => chooseNoise(filter).then(look);
</script>

<div class="filters" role="radiogroup" aria-label={t("noise.title")}>
  {#each FILTERS as noiseFilter (noiseFilter)}
    <button role="radio" aria-checked={app.settings.noiseFilter === noiseFilter} onclick={() => choose(noiseFilter)}>
      <strong>{t(`noise.${noiseFilter}`)}</strong><small>{t(`noise.${noiseFilter}About`)}</small>
      {#if noiseFilter === "strong" && progress !== null}
        <small role="status">{t("noise.fetching")}</small>
        <span class="bar"><i style:transform="scaleX({progress})"></i></span>
      {:else if noiseFilter === "strong" && missing}
        <small>{t("noise.download")}</small>
      {/if}
    </button>
  {/each}
</div>

<style>
  .filters {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  button {
    display: grid;
    align-content: start;
    gap: 3px;
    padding: 14px 16px;
    border-radius: 16px;
    background: var(--raised);
  }
  button:hover {
    background: var(--hover);
  }
  button[aria-checked="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
  .bar {
    height: 6px;
    margin-top: 6px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transform-origin: 0 50%;
    transition: transform 0.2s;
  }
  :global([dir="rtl"]) .bar i {
    transform-origin: 100% 50%;
  }
  small {
    font-size: 13px;
    line-height: 1.35;
    opacity: 0.7;
  }
</style>
