<script lang="ts">
  // Which technology takes the noise out of your voice, if any.
  import { t } from "../lib/i18n.svelte";
  import { app, saveSettings } from "../lib/state.svelte";

  const FILTERS = ["off", "light", "balanced", "strong"] as const;
</script>

<div class="filters" role="radiogroup" aria-label={t("noise.title")}>
  {#each FILTERS as noiseFilter (noiseFilter)}
    <button role="radio" aria-checked={app.settings.noiseFilter === noiseFilter} onclick={() => saveSettings({ noiseFilter })}>
      <strong>{t(`noise.${noiseFilter}`)}</strong><small>{t(`noise.${noiseFilter}About`)}</small>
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
  small {
    font-size: 13px;
    line-height: 1.35;
    opacity: 0.7;
  }
</style>
