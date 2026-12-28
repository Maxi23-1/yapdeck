<script lang="ts">
  // What a DJ would do with the songs in the project.
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../../components/Icon.svelte";
  import { dj } from "./dj.svelte";
  import Drops from "./Drops.svelte";
  import { TOOLS } from "./looks";
  import Mashups from "./Mashups.svelte";
  import Mixes from "./Mixes.svelte";
  import Split from "./Split.svelte";
</script>

<div class="dj">
  <div class="tools" role="tablist" aria-label={t("studio.dj")}>
    {#each TOOLS as { id, icon, color } (id)}
      <button role="tab" aria-selected={dj.tool === id} style:--color={color} onclick={() => (dj.tool = id)}><Icon name={icon} size={22} />{t(`studio.dj.${id}`)}</button>
    {/each}
  </div>
  {#key dj.tool}
    <div class="scroll" role="tabpanel" aria-label={t(`studio.dj.${dj.tool}`)}>
      {#if dj.tool === "mix"}<Mixes />
      {:else if dj.tool === "drop"}<Drops />
      {:else if dj.tool === "mashup"}<Mashups />
      {:else}<Split />{/if}
    </div>
  {/key}
</div>

<style>
  .dj {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .tools {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    flex: none;
    gap: 5px;
    padding: 0 12px 12px;
  }
  .tools button {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 4px;
    height: 62px;
    border-radius: 16px;
    background: var(--raised);
    font-size: 13px;
    font-weight: 660;
    transition: background 0.16s, color 0.16s, transform 0.14s var(--ease);
  }
  .tools button:hover {
    background: color-mix(in srgb, var(--color) 26%, var(--raised));
  }
  .tools button:active {
    transform: scale(0.95);
  }
  .tools [aria-selected="true"],
  .tools [aria-selected="true"]:hover {
    background: var(--color);
    color: var(--ink);
  }
  .scroll {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-height: 0;
    overflow-y: auto;
    padding: 2px 14px 18px;
    animation: rise 0.2s var(--ease);
  }
  .scroll > :global(.nothing) {
    display: grid;
    justify-items: center;
    gap: 12px;
    margin: auto 0;
    padding: 20px 14px 50px;
    color: var(--dim);
    font-size: 14px;
    line-height: 1.45;
    text-align: center;
  }
  .scroll > :global(.about) {
    color: var(--dim);
    font-size: 13.5px;
    line-height: 1.4;
  }
  /* The one thing to do here. */
  .scroll :global(.go) {
    display: flex;
    align-items: center;
    justify-content: center;
    flex: none;
    gap: 9px;
    width: 100%;
    min-height: 48px;
    padding: 6px 16px;
    border-radius: 16px;
    background: var(--accent);
    color: var(--ink);
    font-size: 16px;
    font-weight: 730;
    transition: transform 0.14s var(--ease), opacity 0.14s;
  }
  .scroll :global(.go:hover) {
    transform: scale(1.015);
  }
  .scroll :global(.go:active) {
    transform: scale(0.98);
  }
  .scroll :global(.go:disabled) {
    opacity: 0.4;
    pointer-events: none;
  }
  .scroll :global(h4) {
    margin: 6px 0 -3px;
    font-size: 14px;
    font-weight: 660;
  }
</style>
