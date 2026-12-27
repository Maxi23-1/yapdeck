<script lang="ts">
  // One tall volume in the mixer: a column that fills with colour, its handle, and what is sounding
  // right now inside it.
  import { number } from "../lib/i18n.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import { fromBoost, toBoost } from "./Slider.svelte";

  let {
    value,
    max = 1,
    level = 0,
    muted = false,
    label,
    heading,
    icon,
    onsend,
    onchange,
  }: {
    value: number;
    /** Above 1, 100% sits in the middle. */
    max?: number;
    /** Peak right now, 0 to 1. */
    level?: number;
    muted?: boolean;
    label: string;
    heading: string;
    icon: IconName;
    /** Called while dragging, at most every 40 ms. */
    onsend?: (value: number) => void;
    onchange: (value: number) => unknown;
  } = $props();

  // What the user is setting wins over what is reported, until the report has caught up.
  let held = $state<number | null>(null);
  let pointing = false;
  let changed = false;
  let turn = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const boost = $derived(max > 1);
  const shown = $derived(held ?? value);
  const at = $derived(boost ? toBoost(shown, max) : shown);
  const percent = $derived(`${number(shown * 100)}%`);

  function move(input: HTMLInputElement) {
    const track = input.valueAsNumber;
    held = boost ? fromBoost(track, max, pointing) : track;
    if (boost && held === 1) input.value = "0.5";
    changed = true;
    if (onsend) {
      timer ??= setTimeout(() => {
        timer = undefined;
        if (held !== null) onsend(held);
      }, 40);
    }
  }

  async function commit() {
    pointing = false;
    if (!changed || held === null) return;
    changed = false;
    clearTimeout(timer);
    timer = undefined;
    const mine = ++turn;
    await onchange(held);
    setTimeout(() => {
      if (mine === turn && !changed) held = null;
    }, 250);
  }

  function reset() {
    held = 1;
    changed = true;
    commit();
  }
</script>

<div class={["fader", { muted }]}>
  <span class="heading clip">{heading}</span>
  <div class="column" style:--at={at}>
    {#if boost}<i class="tick"></i>{/if}
    <div class="fill">
      <div class="sound" style:transform="scaleY({muted ? 0 : Math.min(1, Math.sqrt(level))})"></div>
      {#if boost}<i class="tick ink"></i>{/if}
    </div>
    <span class="handle"><Icon name={icon} size={20} /></span>
    <input
      type="range"
      aria-label={label}
      aria-valuetext={percent}
      aria-orientation="vertical"
      min="0"
      max="1"
      step={boost ? 0.005 : 0.01}
      value={at}
      onpointerdown={() => {
        pointing = true;
        addEventListener("pointerup", commit, { once: true });
      }}
      onkeydown={() => (pointing = false)}
      oninput={(event) => move(event.currentTarget)}
      onchange={commit}
      ondblclick={reset}
    />
  </div>
  <span class="percent num">{percent}</span>
</div>

<style>
  .fader {
    display: flex;
    flex-direction: column;
    align-items: center;
    flex: 1;
    min-width: 0;
    max-width: 72px;
    min-height: 0;
  }
  .heading {
    max-width: calc(100% + 10px);
    margin: 0 -5px 6px;
    font-size: 12px;
    font-weight: 560;
    line-height: 16px;
    color: var(--dim);
  }
  .column {
    --cap: 44px;
    position: relative;
    flex: 1;
    width: 100%;
    min-height: 90px;
    border-radius: 17px;
    background: var(--raised);
    container-type: size;
    overflow: hidden;
  }
  .fill {
    position: absolute;
    inset: auto 0 0;
    height: calc(var(--cap) + var(--at) * (100% - var(--cap)));
    border-radius: 17px;
    background: color-mix(in srgb, var(--color) 62%, var(--raised));
    overflow: hidden;
    transition: background 0.2s;
  }
  .sound {
    position: absolute;
    inset: 0;
    background: var(--color);
    transform-origin: bottom;
    will-change: transform;
  }
  .handle {
    position: absolute;
    inset: auto 5px calc(5px + var(--at) * (100% - var(--cap)));
    display: grid;
    place-items: center;
    height: calc(var(--cap) - 10px);
    border-radius: 12px;
    background: #fff;
    color: var(--ink);
    transition: transform 0.14s var(--ease);
  }
  .column:hover .handle {
    transform: scale(1.04);
  }
  .column:active .handle {
    transform: scale(0.95);
  }
  .tick {
    position: absolute;
    inset-inline: 0;
    bottom: calc(50cqh - 1px);
    height: 2px;
    background: linear-gradient(90deg, var(--faint) 9px, transparent 9px calc(100% - 9px), var(--faint) calc(100% - 9px));
  }
  .ink {
    --faint: var(--ink);
    opacity: 0.55;
  }
  .muted .fill {
    background: color-mix(in srgb, var(--text) 16%, var(--raised));
  }
  .muted .handle {
    background: var(--faint);
  }
  .muted .percent {
    color: var(--faint);
    text-decoration: line-through;
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    -webkit-appearance: none;
    appearance: none;
    writing-mode: vertical-lr;
    direction: rtl;
    opacity: 0;
    touch-action: none;
  }
  input::-webkit-slider-runnable-track {
    width: 100%;
    height: 100%;
  }
  input::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 100%;
    height: var(--cap);
  }
  .column:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .percent {
    margin-top: 7px;
    font-size: 14px;
    font-weight: 680;
    line-height: 18px;
  }
</style>
