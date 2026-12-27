<script lang="ts">
  import type { Id } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { app } from "../lib/state.svelte";
  import Modal from "../components/Modal.svelte";
  import { studio } from "./studio.svelte";

  let { onclose }: { onclose: () => void } = $props();

  // A copy of a sound that exists already gets a name that tells them apart.
  const taken = new Set(app.sounds.map((sound) => sound.title));
  const base = studio.project?.name || t("studio.untitled");
  let title = $state(taken.has(base) ? `${base} 2` : base);
  let into = $state.raw<Set<Id>>(new Set(studio.sound?.collections));

  function toggle(id: Id) {
    const next = new Set(into);
    next.has(id) ? next.delete(id) : next.add(id);
    into = next;
  }

  async function save() {
    if (!title.trim()) return;
    onclose();
    await studio.save(null, title.trim(), [...into]);
  }
</script>

<Modal title={t("studio.saveNew")} width={460} {onclose}>
  <!-- svelte-ignore a11y_autofocus -->
  <input class="field" bind:value={title} aria-label={t("sound.title")} dir="auto" autofocus onfocus={(event) => event.currentTarget.select()} onkeydown={(event) => event.key === "Enter" && save()} />
  {#if app.collections.length}
    <p class="dim small-text">{t("sound.collections")}</p>
    <div class="chips">
      {#each app.collections as item (item.id)}
        <button class="chip" aria-pressed={into.has(item.id)} onclick={() => toggle(item.id)}><i style:background={PALETTE[item.color]}></i>{item.emoji ?? ""} {item.name}</button>
      {/each}
    </div>
  {/if}
  {#snippet footer()}
    <button class="btn bare" onclick={onclose}>{t("action.cancel")}</button>
    <button class="btn main" disabled={!title.trim()} onclick={save}>{t("action.save")}</button>
  {/snippet}
</Modal>

<style>
  p {
    margin: 18px 0 8px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip:not([aria-pressed="true"]) {
    background: var(--raised);
  }
  i {
    width: 10px;
    height: 10px;
    border-radius: 4px;
  }
</style>
