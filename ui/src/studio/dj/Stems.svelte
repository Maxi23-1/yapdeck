<script lang="ts">
  // Agrees to the one download that taking songs apart needs.
  import { stems } from "../../dj/split.svelte";
  import { percent } from "../../dj/time";
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../../components/Icon.svelte";

  let { about, other, onget, onother }: { about: string; other: string; onget: () => void; onother: () => void } = $props();
</script>

<div class="ask">
  <p>{about}</p>
  <button class="go" disabled={stems.progress !== null} onclick={onget}><Icon name="download" size={20} />{stems.progress === null ? t("dj.stemsGet") : percent(stems.progress)}</button>
  <button class="btn bare" disabled={stems.progress !== null} onclick={onother}>{other}</button>
</div>

<style>
  .ask {
    display: grid;
    gap: 10px;
    padding: 14px;
    border-radius: 18px;
    background: var(--raised);
  }
  p {
    padding: 0 2px 4px;
    font-size: 14px;
    line-height: 1.45;
  }
</style>
