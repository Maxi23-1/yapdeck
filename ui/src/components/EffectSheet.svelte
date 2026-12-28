<script lang="ts">
  // Picking a voice for its effects. It stays open, to try one after another.
  import type { Id } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import Modal from "./Modal.svelte";
  import VoiceGrid from "./VoiceGrid.svelte";

  let {
    title,
    about,
    value,
    level,
    onchange,
    onclose,
  }: {
    title: string;
    about: string;
    value: Id | null;
    /** Peak right now, 0 to 1. The chosen creature sings along. */
    level: number;
    onchange: (voice: Id | null) => void;
    onclose: () => void;
  } = $props();

  let query = $state("");
</script>

<Modal {title} width={720} tall {onclose}>
  {#snippet top()}
    <div class="top">
      <input class="field" placeholder={t("voices.search")} aria-label={t("voices.search")} spellcheck="false" bind:value={query} />
      <p class="dim small-text">{about}</p>
    </div>
  {/snippet}
  <VoiceGrid {value} {level} {query} onchange={(voice) => onchange(voice?.id ?? null)} />
</Modal>

<style>
  .top {
    display: grid;
    gap: 8px;
  }
</style>
