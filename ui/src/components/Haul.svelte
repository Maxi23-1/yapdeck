<script lang="ts">
  // What was added so far, or how far an import is. For the welcome tour, which hides the pages.
  import { t, tn } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  const working = $derived(app.imports && !app.imports.finished ? app.imports : null);
</script>

<p role="status">
  {#if working}
    <span class="spin"><Icon name="reset" /></span>{t("import.working", { done: working.done, total: working.total })}
  {:else if app.sounds.length}
    <span class="check"><Icon name="check" size={16} /></span>{tn("welcome.have", app.sounds.length)}
  {/if}
</p>

<style>
  p {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 26px;
    margin-inline-start: 4px;
    font-size: 15px;
    font-weight: 640;
  }
  .check {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: #82da88;
    color: var(--ink);
  }
  .spin {
    animation: spin 0.9s linear infinite reverse;
  }
</style>
