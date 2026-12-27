<script lang="ts">
  // Stands where a fader would be: something others, or you, do not hear yet.
  import Icon, { type IconName } from "./Icon.svelte";

  let {
    on = false,
    level = 0,
    label,
    heading,
    icon,
    onclick,
  }: { on?: boolean; level?: number; label: string; heading: string; icon: IconName; onclick: () => void } = $props();
</script>

<div class="invite">
  <span class="heading clip">{heading}</span>
  <button class={{ on }} aria-pressed={on} title={label} {onclick}>
    {#if on}<span class="sound" style:transform="scaleY({Math.min(1, Math.sqrt(level))})"></span>{/if}
    <span class="text">{label}</span>
    <span class="cap"><Icon name={icon} size={20} /></span>
  </button>
</div>

<style>
  .invite {
    display: flex;
    flex-direction: column;
    align-items: center;
    flex: 1;
    min-width: 0;
    max-width: 72px;
    min-height: 0;
    /* As tall as the percentage under a fader. */
    padding-bottom: 25px;
  }
  .heading {
    max-width: calc(100% + 10px);
    margin: 0 -5px 6px;
    font-size: 12px;
    font-weight: 560;
    line-height: 16px;
    color: var(--dim);
  }
  button {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1;
    width: 100%;
    min-height: 90px;
    padding: 5px;
    border-radius: 17px;
    background: color-mix(in srgb, var(--color) 20%, var(--raised));
    overflow: hidden;
    transition: background 0.16s;
  }
  button:hover {
    background: color-mix(in srgb, var(--color) 36%, var(--raised));
  }
  .text {
    position: relative;
    flex: 1;
    display: grid;
    place-content: center;
    min-height: 0;
    margin-inline: -4px;
    font-size: 11px;
    font-weight: 600;
    line-height: 1.2;
    text-align: center;
    hyphens: auto;
    overflow-wrap: anywhere;
    overflow: hidden;
  }
  .cap {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    height: 34px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--color) 42%, var(--raised));
    transition: background 0.16s, color 0.16s;
  }
  button:hover .cap {
    background: var(--color);
    color: var(--ink);
  }
  .on,
  .on:hover {
    background: color-mix(in srgb, var(--color) 62%, var(--raised));
    color: var(--ink);
  }
  .on .cap,
  .on:hover .cap {
    background: #fff;
    color: var(--ink);
  }
  .sound {
    position: absolute;
    inset: 0;
    background: var(--color);
    transform-origin: bottom;
  }
</style>
