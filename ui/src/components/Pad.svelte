<script lang="ts">
  import type { Sound } from "../lib/api";
  import { clock, t, tn } from "../lib/i18n.svelte";
  import { keyLabel } from "../lib/keys";
  import { BRIEF, app, effectiveMode, pauseSound, press, release, soundColor, stopSound } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import Icon from "./Icon.svelte";

  let {
    sound,
    selected,
    selecting,
    opened,
    onselect,
    oncheck,
    onmenu,
    ongrab,
  }: {
    sound: Sound;
    selected: boolean;
    /** Clicks choose the sound instead of playing it. */
    selecting: boolean;
    /** Its panel is open. */
    opened: boolean;
    onselect: (event: MouseEvent) => void;
    /** The round button in the corner. */
    oncheck: (event: MouseEvent) => void;
    onmenu: (event: MouseEvent, atPointer: boolean) => void;
    ongrab: (event: PointerEvent) => void;
  } = $props();

  const playing = $derived(app.playingBySound.get(sound.id));
  /** How many times it is playing over itself. */
  const copies = $derived(playing ? app.playing.filter((item) => item.sound === sound.id).length : 0);
  // In steps that can be told apart, so that a long song does not repaint for nothing.
  const progress = $derived(
    playing ? Math.min(1, Math.round((playing.position / Math.max(0.05, playing.duration)) * 400) / 400) : null,
  );
  const look = $derived(app.settings.padStyle);
  const size = $derived(app.settings.padSize);
  const hold = $derived(effectiveMode(sound) === "hold");

  /** One that is held stops by itself when it is let go. */
  const controls = $derived(!!playing && !hold && !selecting);

  function onpointerdown(event: PointerEvent) {
    if (event.button !== 0) return;
    if (hold && !selecting && !event.ctrlKey && !event.shiftKey) {
      event.currentTarget instanceof HTMLElement && event.currentTarget.setPointerCapture(event.pointerId);
      press(sound);
    } else {
      ongrab(event);
    }
  }

  function onclick(event: MouseEvent) {
    if (selecting || event.ctrlKey || event.metaKey || event.shiftKey) return onselect(event);
    // A click that came from the keyboard has no pointer press before it.
    if (hold && event.detail !== 0) return;
    if (playing?.paused) pauseSound(sound.id, false);
    else press(sound);
  }
</script>

<div
  class={[`pad ${look} ${size}`, { selected, selecting, opened, playing: !!playing, brief: playing && playing.duration < BRIEF, paused: playing?.paused, controls }]}
  data-sound={sound.id}
  style:--color={soundColor(sound)}
  style:--progress={progress ?? 0}
  role="presentation"
  oncontextmenu={(event) => onmenu(event, true)}
>
  <button
    class="face"
    aria-label={selecting ? sound.title : t("sound.play", { title: sound.title })}
    aria-pressed={selecting ? selected : !!playing}
    {onclick}
    {onpointerdown}
    onpointerup={() => hold && release(sound)}
    onpointercancel={() => hold && release(sound)}
  >
    <span class="flood"></span>
    <span class="title" dir="auto">{sound.title}</span>
    {#if look !== "list" && sound.emoji}<span class="emoji">{sound.emoji}</span>{/if}
    <span class="sketch">
      <Bars bars={sound.bars} count={look === "list" ? 60 : size === "small" ? 22 : 30} played={look === "tile" ? null : progress} />
    </span>
    <span class="foot num">
      {#if playing && look !== "list"}{clock(playing.duration - playing.position)}{:else}{clock(sound.duration)}{/if}
      {#if sound.hotkey && app.settings.showHotkeys}<span class="badge clip">{keyLabel(sound.hotkey)}</span>{/if}
    </span>
  </button>
  {#if controls && playing}
    <div class="transport">
      {#if copies > 1}<span class="copies num" title={tn("sound.copies", copies)}>×{copies}</span>{/if}
      <button aria-label="{playing.paused ? t('action.resume') : t('action.pause')}: {sound.title}" title={playing.paused ? t("action.resume") : t("action.pause")} onclick={() => pauseSound(sound.id, !playing.paused)}>
        <Icon name={playing.paused ? "play" : "pause"} size={18} />
      </button>
      <button aria-label="{t('action.stop')}: {sound.title}" title={t("action.stop")} onclick={() => stopSound(sound.id)}><Icon name="stop" size={18} /></button>
    </div>
  {/if}
  {#if sound.favorite}<span class="fav"><Icon name="heartFull" size={14} /></span>{/if}
  <button class="more" aria-label={t("sound.options", { title: sound.title })} onclick={(event) => onmenu(event, false)}>
    <Icon name="more" size={18} />
  </button>
  <button class="check" role="checkbox" aria-checked={selected} aria-label="{t('sounds.select')}: {sound.title}" tabindex={selecting ? -1 : 0} onclick={oncheck}>
    {#if selected}<Icon name="check" size={16} />{/if}
  </button>
</div>

<style>
  .pad {
    position: relative;
    height: 100%;
    border-radius: 18px;
    contain: layout style;
  }
  .face {
    position: relative;
    display: grid;
    grid-template-rows: 1fr auto auto;
    gap: 5px;
    width: 100%;
    height: 100%;
    padding: 12px 13px 10px;
    border-radius: inherit;
    overflow: hidden;
    transition: transform 0.16s var(--ease);
  }
  .face:active {
    transform: scale(0.965);
  }
  .title {
    position: relative;
    font-weight: 660;
    font-size: 14.5px;
    line-height: 1.22;
    letter-spacing: -0.012em;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    align-self: start;
    padding-inline-end: 14px;
    overflow-wrap: anywhere;
  }
  .emoji {
    position: absolute;
    inset-inline-end: 9px;
    bottom: 34px;
    font-size: 34px;
    line-height: 1;
    transform: rotate(-8deg);
    transition: transform 0.25s var(--ease);
  }
  .pad:hover .emoji,
  .playing .emoji {
    transform: rotate(4deg) scale(1.14);
  }
  .sketch {
    position: relative;
    height: 22px;
    width: 58%;
  }
  .foot {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    height: 19px;
    font-size: 12px;
    font-weight: 600;
  }
  .badge {
    max-width: 68%;
    padding: 1px 7px;
    border-radius: 7px;
    font-size: 11.5px;
    font-weight: 700;
  }
  .flood {
    position: absolute;
    inset: 0;
    transform: scaleX(var(--progress));
    transform-origin: left;
    opacity: 0;
  }
  :global([dir="rtl"]) .flood {
    transform-origin: right;
  }
  .playing .flood {
    opacity: 1;
  }
  .brief .flood {
    transition: transform 0.06s linear;
  }
  .more,
  .fav {
    position: absolute;
    top: 7px;
    inset-inline-end: 7px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 9px;
  }
  .more {
    opacity: 0;
  }
  .pad:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .pad:hover .fav {
    opacity: 0;
  }
  /* Takes the place of the emoji while the sound plays. */
  .controls .emoji,
  .controls .badge {
    visibility: hidden;
  }
  .transport {
    position: absolute;
    inset-inline-end: 9px;
    bottom: 9px;
    display: flex;
    gap: 6px;
  }
  .transport button {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 11px;
    background: var(--ink);
    color: #fff;
    transition: transform 0.12s var(--ease);
  }
  .copies {
    align-self: center;
    font-size: 12.5px;
    font-weight: 700;
  }
  /* Asks to be let go on. */
  .paused .transport button:first-of-type {
    background: #fff;
    color: var(--ink);
    animation: wait 1.1s ease-in-out infinite alternate;
  }
  .paused .flood {
    background-image: repeating-linear-gradient(-45deg, rgb(255 255 255 / 0.16) 0 7px, transparent 7px 14px);
  }
  @keyframes wait {
    to {
      transform: scale(1.12);
    }
  }
  .pad.wave .transport button,
  .pad.list .transport button {
    background: var(--solid);
    color: var(--on-solid);
  }
  .transport button:hover {
    transform: scale(1.08);
  }
  .transport button:active {
    transform: scale(0.94);
  }

  /* Sits on the corner, mostly outside, so that it never covers the title. */
  .check {
    position: absolute;
    top: -9px;
    inset-inline-start: -9px;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border: 2px solid var(--dim);
    border-radius: 50%;
    background: var(--bg);
    color: var(--on-solid);
    opacity: 0;
    transform: scale(0.6);
    transition: opacity 0.12s, transform 0.16s var(--ease);
  }
  .check::before {
    content: "";
    position: absolute;
    inset: -5px;
    border-radius: 50%;
  }
  .pad:hover .check,
  .check:focus-visible,
  .selecting .check {
    opacity: 1;
    transform: none;
  }
  .check:hover,
  .selecting:hover .check {
    border-color: var(--text);
    background: var(--hover);
  }
  .selected .check,
  .selected:hover .check {
    z-index: 1;
    background: var(--solid);
    border-color: var(--solid);
  }
  .opened::after,
  .selected::after {
    content: "";
    position: absolute;
    inset: -4px;
    border: 3px solid var(--text);
    border-radius: 21px;
    pointer-events: none;
  }

  /* Solid colour, like a rubber pad. */
  .tile .face {
    background: var(--color);
    color: var(--ink);
    box-shadow:
      inset 0 1.5px 0 rgb(255 255 255 / 0.36),
      inset 0 -3px 0 rgb(0 0 0 / 0.11);
  }
  .tile:hover .face {
    background: color-mix(in srgb, var(--color), white 13%);
  }
  .tile.playing .face {
    background: color-mix(in srgb, var(--color), black 34%);
  }
  .tile .flood {
    background: color-mix(in srgb, var(--color), white 24%);
  }
  .tile .sketch {
    opacity: 0.62;
  }
  .tile .badge {
    background: rgb(20 14 8 / 0.13);
  }
  .tile .more,
  .tile .fav {
    color: var(--ink);
  }
  .tile .more:hover {
    background: rgb(20 14 8 / 0.13);
  }

  /* Dark, with colour only in the waveform. */
  .pad.wave .face,
  .pad.list .face {
    background: var(--pane);
  }
  .pad.wave:hover .face,
  .pad.list:hover .face {
    background: var(--raised);
  }
  .pad.wave .sketch,
  .pad.list .sketch {
    color: var(--color);
  }
  .pad.wave .foot,
  .pad.list .foot {
    color: var(--dim);
  }
  .pad.wave .badge,
  .pad.list .badge {
    background: var(--hover);
    color: var(--text);
  }
  .pad.wave .flood,
  .pad.list .flood {
    background: color-mix(in srgb, var(--color), transparent 84%);
  }
  .pad.wave .more:hover,
  .pad.list .more:hover {
    background: var(--hover);
  }
  .pad.wave .fav,
  .pad.list .fav {
    color: var(--color);
  }

  .small .face {
    padding: 9px 11px 7px;
    gap: 2px;
  }
  .small .title {
    font-size: 13.5px;
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  .small .emoji {
    font-size: 24px;
    bottom: 27px;
  }
  .small .sketch {
    height: 14px;
  }
  .small .transport {
    inset-inline-end: 7px;
    bottom: 7px;
  }
  .small .transport button {
    width: 28px;
    height: 28px;
    border-radius: 9px;
  }
  .large .transport button {
    width: 42px;
    height: 42px;
    border-radius: 13px;
  }
  .large .title {
    font-size: 17px;
  }
  .large .emoji {
    bottom: 38px;
    font-size: 54px;
  }
  .large .sketch {
    height: 32px;
  }

  .list {
    border-radius: 13px;
  }
  .list .face {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 0 48px 0 16px;
  }
  .list .check {
    top: 50%;
    margin-top: -12px;
    inset-inline-start: -12px;
  }
  .list.opened::after,
  .list.selected::after {
    inset: -3px;
    border-radius: 16px;
  }
  .list .title {
    flex: 1;
    align-self: center;
    -webkit-line-clamp: 1;
    line-clamp: 1;
    font-size: 14.5px;
  }
  .list .sketch {
    width: 220px;
    height: 24px;
  }
  .list .foot {
    width: 128px;
  }
  .list .transport {
    top: 50%;
    bottom: auto;
    margin-top: -16px;
    inset-inline-end: 50px;
  }
  .list .transport button {
    width: 32px;
    height: 32px;
  }
  .list .more,
  .list .fav {
    top: 50%;
    margin-top: -14px;
    inset-inline-end: 12px;
  }
  /* Next to the heart, whichever way the title itself is written. */
  :global([dir="rtl"]) .title {
    text-align: right;
  }
</style>
