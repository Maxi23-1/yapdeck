<script lang="ts">
  import { clock, number, t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let {
    wave,
    color,
    cursor,
    start = $bindable(),
    end = $bindable(),
    fadeIn,
    fadeOut,
  }: {
    wave: { duration: number; bars: number[] } | null;
    color: string;
    /** Playback position in seconds of the original. */
    cursor: number | null;
    start: number;
    end: number | null;
    fadeIn: number;
    fadeOut: number;
  } = $props();

  const SHORTEST = 0.05;
  let canvas = $state<HTMLCanvasElement | null>(null);
  let width = $state(800);
  const HEIGHT = 168;

  const total = $derived(wave?.duration ?? 1);
  let view = $state<{ from: number; to: number } | null>(null);
  const from = $derived(view?.from ?? 0);
  const to = $derived(view?.to ?? total);
  const stop = $derived(end ?? total);
  const place = (seconds: number) => ((seconds - from) / (to - from)) * width;

  $effect(() => {
    if (!canvas || !wave) return;
    const scale = devicePixelRatio;
    canvas.width = width * scale;
    canvas.height = HEIGHT * scale;
    const c = canvas.getContext("2d")!;
    c.scale(scale, scale);
    const muted = getComputedStyle(canvas).getPropertyValue("--hover");
    const { bars } = wave;
    const step = 4;
    for (let x = 0; x < width; x += step) {
      const seconds = from + (x / width) * (to - from);
      const a = Math.floor((seconds / total) * bars.length);
      const b = Math.max(a + 1, Math.floor(((seconds + ((to - from) * step) / width) / total) * bars.length));
      let peak = 0;
      for (let at = a; at < b && at < bars.length; at++) peak = Math.max(peak, bars[at]);
      const inside = seconds >= start && seconds <= stop;
      let gain = 1;
      if (inside && fadeIn > 0) gain = Math.min(gain, (seconds - start) / fadeIn);
      if (inside && fadeOut > 0) gain = Math.min(gain, (stop - seconds) / fadeOut);
      const height = Math.max(3, peak * gain * (HEIGHT - 34));
      c.fillStyle = inside ? color : muted;
      c.beginPath();
      c.roundRect(x, (HEIGHT - height) / 2, 2.6, height, 1.3);
      c.fill();
    }
  });

  function drag(event: PointerEvent, which: "start" | "end" | "both") {
    event.preventDefault();
    const track = canvas!.getBoundingClientRect();
    const seconds = (x: number) => from + ((x - track.left) / track.width) * (to - from);
    const [at, a, b] = [seconds(event.clientX), start, stop];
    const move = (now: PointerEvent) => {
      const x = Math.min(total, Math.max(0, seconds(now.clientX)));
      if (which === "start") start = Math.min(x, stop - SHORTEST);
      else if (which === "end") setEnd(Math.max(x, start + SHORTEST));
      else {
        const shift = Math.min(total - b, Math.max(-a, seconds(now.clientX) - at));
        start = a + shift;
        setEnd(b + shift);
      }
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }

  function setEnd(value: number) {
    end = value >= total - 0.001 ? null : value;
  }

  function nudge(event: KeyboardEvent, which: "start" | "end") {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!by) return;
    event.preventDefault();
    const step = by * (event.shiftKey ? 0.5 : 0.02);
    if (which === "start") start = Math.min(stop - SHORTEST, Math.max(0, start + step));
    else setEnd(Math.min(total, Math.max(start + SHORTEST, stop + step)));
  }

  function zoom(factor: number, centre = (from + to) / 2) {
    const span = Math.min(total, Math.max(0.3, (to - from) * factor));
    if (span >= total) return void (view = null);
    const left = Math.min(total - span, Math.max(0, centre - ((centre - from) / (to - from)) * span));
    view = { from: left, to: left + span };
  }

  function onwheel(event: WheelEvent) {
    event.preventDefault();
    const box = canvas!.getBoundingClientRect();
    if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
      if (!view) return;
      const span = to - from;
      const shift = ((event.deltaX || event.deltaY) / box.width) * span;
      const left = Math.min(total - span, Math.max(0, from + shift));
      view = { from: left, to: left + span };
    } else {
      zoom(event.deltaY > 0 ? 1.25 : 0.8, from + ((event.clientX - box.left) / box.width) * (to - from));
    }
  }

  const stamp = (seconds: number) =>
    total >= 60 ? `${clock(Math.floor(seconds))}.${Math.floor((seconds % 1) * 10)}` : `${number(seconds, 2)} s`;
</script>

<div class="trimmer" dir="ltr" bind:clientWidth={width} {onwheel} style:height="{HEIGHT}px">
  <canvas bind:this={canvas} style:height="{HEIGHT}px"></canvas>
  {#if wave}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="range" style:left="{place(start)}px" style:width="{place(stop) - place(start)}px" onpointerdown={(event) => drag(event, "both")}></div>
    {#each [["start", start], ["end", stop]] as const as [which, at] (which)}
      <button
        class="handle {which}"
        style:left="{place(at)}px"
        role="slider"
        aria-label={t(which === "start" ? "editor.start" : "editor.end")}
        aria-valuenow={at}
        aria-valuemin={0}
        aria-valuemax={total}
        aria-valuetext={stamp(at)}
        onpointerdown={(event) => drag(event, which)}
        onkeydown={(event) => nudge(event, which)}><i></i><span class="num">{stamp(at)}</span></button
      >
    {/each}
    {#if cursor !== null}<div class="cursor" style:left="{place(cursor)}px"></div>{/if}
    <div class="zoom">
      <button aria-label={t("editor.zoomOut")} disabled={!view} onclick={() => zoom(1.8)}><Icon name="minimize" size={15} /></button>
      <button aria-label={t("editor.zoomIn")} onclick={() => zoom(0.55)}><Icon name="plus" size={15} /></button>
    </div>
  {:else}
    <div class="loading"></div>
  {/if}
</div>

<style>
  .trimmer {
    position: relative;
    border-radius: 18px;
    background: var(--bg);
    overflow: hidden;
    touch-action: none;
  }
  canvas {
    display: block;
    width: 100%;
  }
  .range {
    position: absolute;
    top: 0;
    bottom: 0;
    background: color-mix(in srgb, var(--text), transparent 95%);
    cursor: grab;
  }
  .range:active {
    cursor: grabbing;
  }
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 24px;
    margin-left: -12px;
    cursor: ew-resize;
    outline-offset: -3px;
  }
  .handle i {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 10px;
    width: 4px;
    border-radius: 4px;
    background: var(--text);
  }
  .handle i::after {
    content: "";
    position: absolute;
    top: 50%;
    left: -4px;
    width: 12px;
    height: 34px;
    margin-top: -17px;
    border-radius: 6px;
    background: var(--text);
  }
  .handle span {
    position: absolute;
    bottom: 7px;
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--text);
    color: var(--bg);
    font-size: 12px;
    font-weight: 650;
    white-space: nowrap;
  }
  .start span {
    left: 18px;
  }
  .end span {
    right: 18px;
  }
  .cursor {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--text);
    pointer-events: none;
  }
  .zoom {
    position: absolute;
    top: 8px;
    right: 8px;
    display: flex;
    gap: 4px;
  }
  .zoom button {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 9px;
    background: var(--raised);
  }
  .zoom button:hover {
    background: var(--hover);
  }
  .zoom button:disabled {
    opacity: 0.4;
  }
  .loading {
    position: absolute;
    inset: 48% 20%;
    border-radius: 9px;
    background: var(--raised);
    animation: fade 0.8s ease-in-out infinite alternate;
  }
</style>
