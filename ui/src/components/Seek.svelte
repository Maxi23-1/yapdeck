<script lang="ts">
  // Moves through a sound that plays. Hovering tells the time under the pointer, dragging goes there.
  import type { Snippet } from "svelte";
  import { call } from "../lib/bridge";
  import type { Playing } from "../lib/api";
  import { clock, t } from "../lib/i18n.svelte";

  let {
    item,
    title,
    marker = "var(--text)",
    children,
  }: {
    item: Pick<Playing, "id" | "position" | "duration">;
    title: string;
    /** Colour of the line under the pointer. */
    marker?: string;
    /** Draws the bar. Gets how much of it has played, 0 to 1. */
    children: Snippet<[number]>;
  } = $props();

  let hover = $state<number | null>(null);
  let dragging = $state(false);
  /** Where it was let go, until the sound gets there. */
  let landing = $state<{ id: number; part: number } | null>(null);
  let settled: ReturnType<typeof setTimeout>;

  const part = $derived(Math.min(1, item.position / Math.max(0.05, item.duration)));
  const shown = $derived(dragging && hover !== null ? hover : landing?.id === item.id ? landing.part : part);

  function partAt(event: PointerEvent): number {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const at = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width));
    return document.documentElement.dir === "rtl" ? 1 - at : at;
  }

  function go(wanted: number) {
    // The very end would only stop it.
    const to = Math.min(0.999, Math.max(0, wanted));
    landing = { id: item.id, part: to };
    clearTimeout(settled);
    settled = setTimeout(() => (landing = null), 250);
    call("seek", { id: item.id, seconds: to * item.duration }).catch(() => {});
  }

  function onkeydown(event: KeyboardEvent) {
    const step = Math.max(1, Math.min(5, item.duration / 20)) / Math.max(0.05, item.duration);
    const right = document.documentElement.dir === "rtl" ? -step : step;
    const to = { Home: 0, End: 1, ArrowUp: shown + step, ArrowDown: shown - step, ArrowLeft: shown - right, ArrowRight: shown + right }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    go(to);
  }

  $effect(() => () => clearTimeout(settled));
</script>

<div
  class="seek"
  role="slider"
  tabindex="0"
  aria-label="{t('action.seek')}: {title}"
  aria-valuemin={0}
  aria-valuemax={Math.round(item.duration)}
  aria-valuenow={Math.round(shown * item.duration)}
  aria-valuetext={clock(shown * item.duration)}
  onpointermove={(event) => (hover = partAt(event))}
  onpointerleave={() => !dragging && (hover = null)}
  onpointerdown={(event) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    hover = partAt(event);
    dragging = true;
  }}
  onpointerup={(event) => {
    if (!dragging) return;
    dragging = false;
    go(partAt(event));
    if (!event.currentTarget.matches(":hover") || event.pointerType === "touch") hover = null;
  }}
  onpointercancel={() => ((dragging = false), (hover = null))}
  {onkeydown}
>
  {@render children(shown)}
  {#if hover !== null}
    <span class={["marker", { dragging }]} style:inset-inline-start="{hover * 100}%" style:background={marker}></span>
    <span class="bubble num" style:inset-inline-start="{hover * 100}%">{clock(hover * item.duration)}</span>
  {/if}
</div>

<style>
  .seek {
    position: relative;
    width: 100%;
    height: 100%;
    border-radius: 6px;
    touch-action: none;
  }
  .marker,
  .bubble {
    position: absolute;
    pointer-events: none;
  }
  .marker {
    top: -2px;
    bottom: -2px;
    width: 2px;
    margin-inline-start: -1px;
    border-radius: 2px;
  }
  .marker.dragging {
    width: 3px;
  }
  .bubble {
    bottom: calc(100% + var(--lift, 6px));
    padding: 3px 9px;
    border-radius: 9px;
    background: var(--solid);
    color: var(--on-solid);
    font-size: 12.5px;
    font-weight: 660;
    line-height: 1.4;
    transform: translateX(-50%);
    z-index: 5;
  }
  :global([dir="rtl"]) .bubble {
    transform: translateX(50%);
  }
</style>
