<script lang="ts">
  // What was done, in a few words, and a way to hear it once more.
  import { t } from "../../lib/i18n.svelte";
  import Icon from "../../components/Icon.svelte";
  import { studio } from "../studio.svelte";
  import { dj } from "./dj.svelte";

  let { facts }: { facts: string[] } = $props();
  const isPlaying = $derived(!!studio.playing && !studio.playing.paused);
</script>

<div class="said">
  <button aria-label={isPlaying ? t("action.stop") : t("studio.dj.listen")} title={isPlaying ? t("action.stop") : t("studio.dj.listen")} onclick={() => (isPlaying ? studio.stop() : dj.again())}><Icon name={isPlaying ? "stop" : "play"} size={20} /></button>
  <p aria-live="polite">{facts.join(" ")}</p>
</div>

<style>
  .said {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  button {
    display: grid;
    place-items: center;
    flex: none;
    width: 42px;
    height: 42px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--ink);
    transition: transform 0.12s var(--ease);
  }
  button:hover {
    transform: scale(1.06);
  }
  button:active {
    transform: scale(0.94);
  }
  p {
    font-size: 13.5px;
    line-height: 1.4;
  }
</style>
