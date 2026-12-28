<script lang="ts">
  // Changes a sound in one move, on top of whatever voice is on: yours, or that of an app.
  import type { Quick } from "../lib/api";
  import { number, t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { controls, isChanged, NEUTRAL } from "../lib/quick";
  import Icon, { type IconName } from "./Icon.svelte";

  let {
    quick,
    onchange,
    onkeep,
  }: {
    quick: Quick;
    onchange: (change: Partial<Quick>) => void;
    /** Saves the voice as it sounds now. Without it there are only the controls, always open. */
    onkeep?: () => void;
  } = $props();

  type Slides = "pitch" | "speed" | "size" | "echo";
  type Flips = "reverse" | "invert" | "stutter" | "dizzy";

  const signed = (value: number) => (value > 0 ? "+" : "") + number(value);
  /** `least` is where the slider starts. Speed moves evenly by ear, so it is on a scale of its own. */
  const SLIDES: { id: Slides; icon: IconName; color: string; least: number; most: number; step: number; show: (value: number) => string }[] = [
    { id: "pitch", icon: "note", color: PALETTE[6], least: -12, most: 12, step: 1, show: signed },
    { id: "speed", icon: "gauge", color: PALETTE[2], least: -10, most: 10, step: 1, show: (value) => `${number(value, 2)}×` },
    { id: "size", icon: "size", color: PALETTE[4], least: -100, most: 100, step: 5, show: signed },
    { id: "echo", icon: "echo", color: PALETTE[8], least: 0, most: 100, step: 5, show: (value) => `${number(value)}%` },
  ];
  const FLIPS: { id: Flips; icon: IconName; color: string }[] = [
    { id: "reverse", icon: "reverse", color: PALETTE[1] },
    { id: "invert", icon: "invert", color: PALETTE[9] },
    { id: "stutter", icon: "stutter", color: PALETTE[0] },
    { id: "dizzy", icon: "spiral", color: PALETTE[5] },
  ];

  const toTrack = (id: Slides, value: number) => (id === "speed" ? Math.round(Math.log2(value) * 10) : value);
  const fromTrack = (id: Slides, track: number) => (id === "speed" ? Math.round(2 ** (track / 10) * 100) / 100 : track);

  const changed = $derived(controls.filter((control) => isChanged(quick, control)));
  const reset = (control: keyof Quick) => onchange({ [control]: NEUTRAL[control] });

  const STORE = "quick-closed";
  let unfolded = $state(true);
  try {
    unfolded = localStorage.getItem(STORE) === null;
  } catch {
    // Not remembered, then.
  }
  const open = $derived(unfolded || !onkeep);
  function fold(next: boolean) {
    unfolded = next;
    try {
      if (next) localStorage.removeItem(STORE);
      else localStorage.setItem(STORE, "1");
    } catch {
      // Not remembered, then.
    }
  }

  function describe(control: keyof Quick): string {
    const slide = SLIDES.find((item) => item.id === control);
    const name = t(`quick.${control}`);
    return slide ? `${name} ${slide.show(quick[slide.id])}` : name;
  }
  const colorOf = (control: keyof Quick) => [...SLIDES, ...FLIPS].find((item) => item.id === control)!.color;
</script>

{#snippet actions()}
  <button class="act keep" disabled={!changed.length} aria-label={t("quick.keep")} title={t("quick.keep")} onclick={onkeep}>
    <Icon name="plus" size={17} /><span>{t("quick.keep")}</span>
  </button>
  <button class={["act", { lit: changed.length }]} disabled={!changed.length} aria-label={t("quick.reset")} title={t("quick.reset")} onclick={() => onchange(NEUTRAL)}>
    <Icon name="reset" size={17} /><span>{t("quick.reset")}</span>
  </button>
{/snippet}

<div class={["strip", { closed: !open, plain: !onkeep }]} role="group" aria-label={t("quick.title")}>
  {#if open}
    {#each SLIDES as { id, icon, color, least, most, step, show } (id)}
      {const value = $derived(quick[id])}
      {const track = $derived(toTrack(id, value))}
      <div class={["slide", { on: isChanged(quick, id) }]} style:--color={color} style:--at={(track - least) / (most - least)} style:--zero={-least / (most - least)}>
        <span class="head"><span class="clip">{t(`quick.${id}`)}</span><b class="num" dir="ltr">{show(value)}</b></span>
        <div class="track">
          <i class="fill"></i>
          <span class="handle"><Icon name={icon} /></span>
          <input
            type="range"
            aria-label={t(`quick.${id}`)}
            aria-valuetext={show(value)}
            title={t("quick.hint")}
            min={least}
            max={most}
            {step}
            value={track}
            oninput={(event) => onchange({ [id]: fromTrack(id, event.currentTarget.valueAsNumber) })}
            ondblclick={() => reset(id)}
          />
        </div>
      </div>
    {/each}
    {#each FLIPS as { id, icon, color } (id)}
      <button class={["flip", id]} aria-pressed={quick[id]} style:--color={color} onclick={() => onchange({ [id]: !quick[id] })}>
        <span class="icon"><Icon name={icon} size={22} /></span>
        <span class="clip">{t(`quick.${id}`)}</span>
      </button>
    {/each}
    {#if onkeep}
      <div class="actions">
        {@render actions()}
        <button class="act fold" aria-expanded="true" aria-label={t("quick.close")} title={t("quick.close")} onclick={() => fold(false)}><Icon name="chevron" /></button>
      </div>
    {/if}
  {:else}
    <button class="opener" aria-expanded="false" onclick={() => fold(true)}>
      <Icon name="wand" /><strong>{t("quick.title")}</strong>
      {#if !changed.length}<span class="dim clip">{t("quick.about")}</span>{/if}
    </button>
    {#if changed.length}
      <div class="chips">
        {#each changed as control (control)}
          <button style:background={colorOf(control)} title={t("quick.undo")} onclick={() => reset(control)}><span dir="auto">{describe(control)}</span><Icon name="close" size={13} /></button>
        {/each}
      </div>
      {@render actions()}
    {/if}
    <button class="act fold" aria-expanded="false" aria-label={t("quick.open")} title={t("quick.open")} onclick={() => fold(true)}><Icon name="chevron" /></button>
  {/if}
</div>

<style>
  .strip {
    --cap: 38px;
    flex: none;
    display: flex;
    align-items: stretch;
    gap: 8px;
    margin: 4px 12px 10px;
    padding: 10px 10px 10px 14px;
    border-radius: 22px;
    background: var(--pane);
  }
  .strip.plain {
    margin: 0;
    padding: 0;
    border-radius: 0;
    background: none;
  }
  .slide {
    flex: 1.9;
    min-width: 0;
    margin-inline-end: 4px;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
    height: 20px;
    padding-inline: 2px;
    font-size: 13px;
    font-weight: 620;
    line-height: 16px;
  }
  .head b {
    color: var(--faint);
    font-weight: 700;
  }
  .on .head b {
    color: var(--text);
  }
  .track {
    position: relative;
    height: calc(var(--cap) + 6px);
    border-radius: 15px;
    background: var(--raised);
    overflow: hidden;
  }
  .fill,
  .handle {
    position: absolute;
    inset-block: 3px;
  }
  .fill {
    /* From the neutral place to the far edge of the handle. */
    --start: calc(var(--at) * (100% - var(--cap) - 6px));
    --end: calc((1 - var(--at)) * (100% - var(--cap) - 6px));
    inset-block: 0;
    inset-inline: min(var(--start), calc(var(--zero) * 100%)) min(var(--end), calc((1 - var(--zero)) * 100%));
    border-radius: 15px;
    background: var(--color);
    opacity: 0;
  }
  .on .fill {
    opacity: 1;
  }
  .handle {
    inset-inline-start: calc(3px + var(--at) * (100% - var(--cap) - 6px));
    display: grid;
    place-items: center;
    width: var(--cap);
    border-radius: 12px;
    background: #fff;
    color: #17130f;
    transition: transform 0.14s var(--ease);
  }
  .track:hover .handle {
    transform: scale(1.05);
  }
  .track:active .handle {
    transform: scale(0.94);
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    -webkit-appearance: none;
    appearance: none;
    opacity: 0;
    touch-action: none;
  }
  input::-webkit-slider-runnable-track {
    height: 100%;
  }
  input::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: calc(var(--cap) + 6px);
    height: 100%;
  }
  .track:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .flip {
    flex: 1;
    display: grid;
    align-content: center;
    justify-items: center;
    gap: 3px;
    min-width: 0;
    padding: 4px 3px;
    border-radius: 16px;
    background: var(--raised);
    font-size: 12.5px;
    font-weight: 620;
    line-height: 16px;
    transition: background 0.14s, transform 0.14s var(--ease);
  }
  .flip .clip {
    max-width: 100%;
  }
  .flip:hover {
    background: var(--hover);
  }
  .flip:active {
    transform: scale(0.94);
  }
  .flip[aria-pressed="true"] {
    background: var(--color);
    color: var(--ink);
  }
  .icon {
    transition: transform 0.32s var(--ease);
  }
  .reverse[aria-pressed="true"] .icon {
    animation: rewind 0.36s var(--ease);
  }
  .invert[aria-pressed="true"] .icon {
    transform: rotate(180deg);
  }
  .stutter[aria-pressed="true"] .icon {
    animation: jump 0.3s steps(3);
  }
  .dizzy[aria-pressed="true"] .icon {
    transform: rotate(-360deg);
  }
  @keyframes rewind {
    from {
      transform: translateX(12px);
      opacity: 0;
    }
  }
  @keyframes jump {
    from {
      transform: translateX(-9px);
    }
  }

  .actions {
    flex: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    margin-inline-start: 4px;
  }
  .act {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    min-width: 30px;
    padding: 0;
    border-radius: 10px;
    color: var(--dim);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    transition: background 0.12s, color 0.12s;
  }
  .act:hover {
    background: var(--raised);
    color: var(--text);
  }
  .act:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
  .act.lit,
  .act.lit:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .act span {
    display: none;
  }
  .actions .fold {
    grid-column: 1 / -1;
    transform: scaleY(-1);
  }

  .closed {
    align-items: center;
    gap: 6px;
    padding: 5px 7px 5px 14px;
    border-radius: 17px;
  }
  .closed .act {
    flex: none;
    height: 34px;
    min-width: 34px;
  }
  .opener {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    height: 34px;
  }
  .opener:only-of-type,
  .opener:has(.dim) {
    flex: 1;
  }
  .opener strong {
    font-weight: 660;
    white-space: nowrap;
  }
  .chips {
    flex: 1;
    display: flex;
    gap: 5px;
    min-width: 0;
    margin-inline-start: 8px;
    overflow: hidden;
  }
  .chips button {
    flex: none;
    display: flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding-inline: 11px 8px;
    border-radius: 99px;
    color: var(--ink);
    font-size: 13px;
    font-weight: 640;
  }

  @media (max-width: 860px) {
    .strip {
      gap: 6px;
    }
    .slide {
      flex: 1.55;
    }
    .flip {
      padding-inline: 2px;
      font-size: 12px;
      letter-spacing: -0.015em;
    }
    .plain .slide {
      flex: 1.8;
      margin-inline-end: 2px;
    }
    .plain .head {
      gap: 3px;
      font-size: 12px;
      letter-spacing: -0.015em;
    }
  }
  @media (min-width: 1120px) {
    .strip {
      gap: 10px;
      padding-inline-start: 18px;
    }
    .slide {
      flex: 2.2;
      margin-inline-end: 8px;
    }
    .act span {
      display: block;
    }
    .actions {
      grid-template-columns: auto 1fr;
    }
    .actions .keep {
      grid-column: 1 / -1;
    }
    .actions .fold {
      grid-column: auto;
      padding-inline: 8px;
    }
    .act:not(.fold) {
      padding-inline: 11px;
    }
  }
</style>
