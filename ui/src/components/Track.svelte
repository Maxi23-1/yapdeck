<script lang="ts">
  // One sound in a list: its colour and emoji, its name and how long it is.
  import type { Sound } from "../lib/api";
  import { clock, t } from "../lib/i18n.svelte";
  import { soundColor } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import Icon from "./Icon.svelte";

  let { sound, failed = false, faded = false, wide = false }: { sound: Sound; failed?: boolean; faded?: boolean; /** Has room for the outline. */ wide?: boolean } = $props();
</script>

<span class={["cover", { faded }]} style:background={soundColor(sound)}>
  <span class="face">{#if sound.emoji}{sound.emoji}{:else}<Icon name="wave" size={18} />{/if}</span>
  <span class="play"><Icon name="play" size={18} /></span>
</span>
<span class={["text", { faded }]}>
  <strong class="clip" dir="auto">{sound.title}</strong>
  {#if failed}<small class="failed clip"><Icon name="warning" size={14} />{t("queue.failed")}</small>{/if}
</span>
{#if wide}<span class="wave" style:color={soundColor(sound)}><Bars bars={sound.bars} count={52} /></span>{/if}
<span class="time num">{clock(sound.duration)}</span>

<style>
  .cover {
    position: relative;
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 12px;
    color: var(--ink);
    font-size: 21px;
  }
  .cover span {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }
  .play {
    opacity: 0;
    transform: scale(0.6);
    transition: opacity 0.12s, transform 0.16s var(--ease);
  }
  :global(.sizer:not(.sorting) .main):hover .play,
  :global(.sizer:not(.sorting) .main):focus-visible .play {
    opacity: 1;
    transform: none;
  }
  :global(.sizer:not(.sorting) .main):hover .face,
  :global(.sizer:not(.sorting) .main):focus-visible .face {
    opacity: 0;
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  strong {
    display: block;
    font-weight: 620;
    font-size: 14.5px;
  }
  .faded {
    opacity: 0.6;
  }
  .failed {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--bad);
    font-size: 12.5px;
    font-weight: 560;
  }
  .wave {
    width: 28%;
    max-width: 260px;
    height: 26px;
  }
  .time {
    flex: none;
    color: var(--dim);
    font-size: 13px;
    font-weight: 560;
  }
  :global([dir="rtl"]) strong {
    text-align: right;
  }
</style>
