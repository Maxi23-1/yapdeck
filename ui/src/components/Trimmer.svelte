<script lang="ts">
  // The recording as a timeline: a ruler to choose where it plays from, the part that is kept, and
  // all of it below, to move around in when it is zoomed in.
  import { clock, number, t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";
  import { marks, stamp } from "./ruler";

  let {
    wave,
    color,
    cursor,
    playing,
    start = $bindable(),
    end = $bindable(),
    fadeIn,
    fadeOut,
    onseek,
  }: {
    wave: { duration: number; bars: number[] } | null;
    color: string;
    /** Where it plays, or where it would begin, in seconds of the original. */
    cursor: number;
    playing: boolean;
    start: number;
    end: number | null;
    fadeIn: number;
    fadeOut: number;
    /** `done` is false while the line is still being dragged. */
    onseek: (seconds: number, done: boolean) => void;
  } = $props();

  const SHORTEST = 0.05;
  const HEIGHT = 156;
  const RULER = 26;
  const WHOLE = 30;
  let canvas = $state<HTMLCanvasElement | null>(null);
  let overview = $state<HTMLCanvasElement | null>(null);
  let width = $state(800);

  const total = $derived(wave?.duration ?? 1);
  let view = $state<{ from: number; to: number } | null>(null);
  const from = $derived(view?.from ?? 0);
  const to = $derived(view?.to ?? total);
  const stop = $derived(end ?? total);
  const place = (seconds: number) => ((seconds - from) / (to - from)) * width;
  const share = (seconds: number) => `${(seconds / total) * 100}%`;
  const ticks = $derived(marks(from, to, width));

  function draw(node: HTMLCanvasElement, height: number, from: number, to: number, step: number, faded: boolean) {
    const scale = devicePixelRatio;
    node.width = width * scale;
    node.height = height * scale;
    const c = node.getContext("2d")!;
    c.scale(scale, scale);
    const muted = getComputedStyle(node).getPropertyValue("--hover");
    const { bars } = wave!;
    for (let x = 0; x < width; x += step) {
      const seconds = from + (x / width) * (to - from);
      const a = Math.floor((seconds / total) * bars.length);
      const b = Math.max(a + 1, Math.floor(((seconds + ((to - from) * step) / width) / total) * bars.length));
      let peak = 0;
      for (let at = a; at < b && at < bars.length; at++) peak = Math.max(peak, bars[at]);
      const inside = seconds >= start && seconds <= stop;
      let gain = 1;
      if (faded && inside && fadeIn > 0) gain = Math.min(gain, (seconds - start) / fadeIn);
      if (faded && inside && fadeOut > 0) gain = Math.min(gain, (stop - seconds) / fadeOut);
      const tall = Math.max(faded ? 3 : 2, peak * gain * (height - (faded ? 30 : 8)));
      c.fillStyle = inside ? color : muted;
      c.beginPath();
      c.roundRect(x, (height - tall) / 2, step * 0.65, tall, step * 0.32);
      c.fill();
    }
  }
  $effect(() => {
    if (canvas && wave) draw(canvas, HEIGHT, from, to, 4, true);
  });
  $effect(() => {
    if (overview && wave) draw(overview, WHOLE, 0, total, 3, false);
  });

  /** The view follows what plays, a page at a time. Not while somebody holds something. */
  let holding = $state(false);
  $effect(() => {
    if (!playing || holding || !view) return;
    if (cursor < view.from || cursor > view.to) look(cursor - (view.to - view.from) * 0.08);
  });

  function look(left: number, span = to - from) {
    left = Math.min(total - span, Math.max(0, left));
    view = { from: left, to: left + span };
  }

  /** Calls `move` with the moment under the pointer until it is let go. Beyond the edge the view moves along. */
  function follow(event: PointerEvent, move: (seconds: number) => void, done?: () => void) {
    event.preventDefault();
    const track = canvas!.getBoundingClientRect();
    let x = event.clientX;
    let frame = 0;
    holding = true;
    const now = () => Math.min(total, Math.max(0, from + ((Math.min(track.right, Math.max(track.left, x)) - track.left) / track.width) * (to - from)));
    const pull = () => {
      const over = x < track.left ? x - track.left : x > track.right ? x - track.right : 0;
      if (over && view) {
        look(from + (Math.sign(over) * Math.min(60, Math.abs(over)) * (to - from)) / 2400);
        move(now());
      }
      frame = requestAnimationFrame(pull);
    };
    const moved = (event: PointerEvent) => {
      x = event.clientX;
      move(now());
    };
    const up = () => {
      cancelAnimationFrame(frame);
      removeEventListener("pointermove", moved);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
      holding = false;
      done?.();
    };
    frame = requestAnimationFrame(pull);
    addEventListener("pointermove", moved);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
    return now();
  }

  /** The line goes where somebody points, and along with them. */
  function scrub(event: PointerEvent) {
    if (event.button === 1) return pan(event);
    if (event.button !== 0) return;
    let last = 0;
    const go = (seconds: number) => onseek((last = seconds), false);
    go(follow(event, go, () => onseek(last, true)));
  }

  /** The wheel, pressed, holds the recording itself. */
  function pan(event: PointerEvent) {
    event.preventDefault();
    const [x, left, span] = [event.clientX, from, to - from];
    const move = (now: PointerEvent) => view && look(left - ((now.clientX - x) / width) * span);
    const up = () => (removeEventListener("pointermove", move), removeEventListener("pointerup", up));
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }

  function setStart(value: number) {
    start = Math.max(0, Math.min(value, stop - SHORTEST));
  }
  function setEnd(value: number) {
    value = Math.max(value, start + SHORTEST);
    end = value >= total - 0.001 ? null : value;
  }
  function shift(event: PointerEvent) {
    const [a, b] = [start, stop];
    const at = follow(event, (now) => {
      const by = Math.min(total - b, Math.max(-a, now - at));
      start = a + by;
      setEnd(b + by);
    });
  }

  function nudge(event: KeyboardEvent, change: (by: number) => void) {
    const by = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!by) return;
    event.preventDefault();
    change(by * (event.shiftKey ? 0.5 : 0.02));
  }
  /** What moves by keyboard stays on screen. */
  function reveal(seconds: number) {
    if (view && (seconds < from || seconds > to)) look(seconds - (to - from) / 2);
  }

  function zoom(factor: number, centre = cursor >= from && cursor <= to ? cursor : (from + to) / 2) {
    const span = Math.min(total, Math.max(0.3, (to - from) * factor));
    if (span >= total) return void (view = null);
    look(centre - ((centre - from) / (to - from)) * span, span);
  }

  function onwheel(event: WheelEvent) {
    event.preventDefault();
    const box = canvas!.getBoundingClientRect();
    if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
      if (view) look(from + ((event.deltaX || event.deltaY) / box.width) * (to - from));
    } else {
      zoom(event.deltaY > 0 ? 1.25 : 0.8, from + ((event.clientX - box.left) / box.width) * (to - from));
    }
  }

  /** Below, the view is dragged, or comes to where somebody points. */
  function browse(event: PointerEvent) {
    if (!view || event.button !== 0) return;
    event.preventDefault();
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const at = (x: number) => ((x - box.left) / box.width) * total;
    const span = to - from;
    const held = at(event.clientX);
    const grip = held >= from && held <= to ? held - from : span / 2;
    const move = (now: PointerEvent) => look(at(now.clientX) - grip);
    const up = () => (removeEventListener("pointermove", move), removeEventListener("pointerup", up), (holding = false));
    holding = true;
    move(event);
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
  }

  const read = (seconds: number) => stamp(seconds, total, clock, (value) => `${number(value, 2)} s`);
</script>

<div class="trimmer" dir="ltr" style:--color={color}>
  <div class="stage" bind:clientWidth={width} {onwheel} style:height="{RULER + HEIGHT}px">
    <canvas bind:this={canvas} style:top="{RULER}px" style:height="{HEIGHT}px"></canvas>
    {#if wave}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="area" onpointerdown={scrub}></div>
      <div class="ruler" aria-hidden="true">
        {#each ticks as mark (mark.at)}<i class={{ big: mark.name }} style:left="{place(mark.at)}px">{#if mark.name}<span class="num">{mark.name}</span>{/if}</i>{/each}
      </div>
      {#each [["start", start], ["end", stop]] as const as [which, at] (which)}
        <button
          class="handle {which}"
          style:left="{place(at)}px"
          style:top="{RULER}px"
          role="slider"
          aria-label={t(which === "start" ? "editor.start" : "editor.end")}
          title={t(which === "start" ? "editor.start" : "editor.end")}
          aria-valuenow={at}
          aria-valuemin={0}
          aria-valuemax={total}
          aria-valuetext={read(at)}
          onpointerdown={(event) => event.button === 0 && follow(event, which === "start" ? setStart : setEnd)}
          onkeydown={(event) => nudge(event, (by) => which === "start" ? (setStart(start + by), reveal(start)) : (setEnd(stop + by), reveal(end ?? total)))}><i></i><span class="num">{read(at)}</span></button
        >
      {/each}
      {#if start > 0 || end !== null}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="hold" title={t("editor.moveTrim")} style:left="{place(start)}px" style:width="{place(stop) - place(start)}px" style:top="{RULER}px" onpointerdown={shift}></div>
      {/if}
      <div
        class="cursor"
        role="slider"
        tabindex="0"
        aria-label={t("editor.position")}
        aria-valuenow={cursor}
        aria-valuemin={0}
        aria-valuemax={total}
        aria-valuetext={read(cursor)}
        hidden={cursor < from || cursor > to}
        style:left="{place(cursor)}px"
        onpointerdown={scrub}
        onkeydown={(event) => nudge(event, (by) => onseek(Math.min(total, Math.max(0, cursor + by * 5)), true))}
      >
        <b class="num" style:--off="{Math.max(0, 32 - place(cursor)) - Math.max(0, place(cursor) - width + 32)}px">{read(cursor)}</b>
      </div>
      <div class="zoom" style:top="{RULER + 14}px">
        <button aria-label={t("editor.zoomOut")} title={t("editor.zoomOut")} disabled={!view} onclick={() => zoom(1.8)}><Icon name="minimize" size={15} /></button>
        <button aria-label={t("editor.zoomIn")} title={t("editor.zoomIn")} onclick={() => zoom(0.55)}><Icon name="plus" size={15} /></button>
      </div>
    {:else}
      <div class="loading"></div>
    {/if}
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class={["whole", { near: view }]} style:height="{WHOLE}px" onpointerdown={browse} {onwheel}>
    <canvas bind:this={overview} style:height="{WHOLE}px"></canvas>
    {#if view}<div class="window" style:left={share(from)} style:width={share(to - from)}></div>{/if}
    {#if wave}<i style:left={share(cursor)}></i>{/if}
  </div>
</div>

<style>
  .trimmer {
    border-radius: 18px;
    background: var(--bg);
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }
  .stage {
    position: relative;
    overflow: hidden;
  }
  canvas {
    position: absolute;
    left: 0;
    width: 100%;
    pointer-events: none;
  }
  .area {
    position: absolute;
    inset: 0;
    cursor: text;
  }
  .ruler {
    position: absolute;
    inset: 0 0 auto;
    height: 26px;
    background: color-mix(in srgb, var(--raised) 60%, transparent);
    pointer-events: none;
  }
  .ruler i {
    position: absolute;
    bottom: 0;
    width: 1px;
    height: 5px;
    background: var(--faint);
  }
  .ruler .big {
    height: 9px;
  }
  .ruler span {
    position: absolute;
    bottom: 5px;
    left: 5px;
    font-size: 11.5px;
    font-style: normal;
    font-weight: 600;
    line-height: 14px;
    color: var(--dim);
    white-space: nowrap;
  }
  .handle {
    position: absolute;
    bottom: 0;
    width: 26px;
    cursor: ew-resize;
    outline-offset: -3px;
  }
  /* Most of each is on the inside, where it can be reached at the very edge too. */
  .start {
    margin-left: -8px;
  }
  .end {
    margin-left: -18px;
  }
  .handle i {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 6px;
    width: 4px;
    border-radius: 4px;
    background: var(--color);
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
    background: var(--color);
  }
  .handle span {
    position: absolute;
    bottom: 7px;
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--color);
    color: var(--ink);
    font-size: 12px;
    font-weight: 650;
    white-space: nowrap;
    pointer-events: none;
  }
  .end i {
    left: 16px;
  }
  .start span {
    left: 14px;
  }
  .end span {
    right: 14px;
  }
  /* What is kept, to be moved as a whole. */
  .hold {
    position: absolute;
    height: 8px;
    background: var(--color);
    opacity: 0.6;
    cursor: grab;
  }
  .hold:hover {
    opacity: 1;
  }
  .hold:active {
    cursor: grabbing;
  }
  .cursor {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 15px;
    margin-left: -7.5px;
    cursor: ew-resize;
    outline: none;
    /* Only its head, or it would lie on the handles. */
    pointer-events: none;
  }
  .cursor::before {
    content: "";
    position: absolute;
    inset: 12px 6.5px 0;
    border-radius: 2px;
    background: var(--text);
  }
  .cursor b {
    position: absolute;
    top: 3px;
    left: 50%;
    padding: 0 7px;
    border-radius: 7px;
    background: var(--text);
    color: var(--bg);
    font-size: 11.5px;
    font-weight: 700;
    line-height: 20px;
    white-space: nowrap;
    transform: translateX(calc(-50% + var(--off)));
    pointer-events: auto;
  }
  .cursor:focus-visible b {
    outline: 2px solid var(--accent);
  }
  .zoom {
    position: absolute;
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
  .whole {
    position: relative;
    border-top: 3px solid var(--pane);
    opacity: 0.6;
  }
  .near {
    opacity: 1;
    cursor: grab;
  }
  .near:active {
    cursor: grabbing;
  }
  .window {
    position: absolute;
    inset-block: 0;
    min-width: 14px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--text) 14%, transparent);
    box-shadow: inset 0 0 0 2px var(--text);
  }
  .whole i {
    position: absolute;
    inset-block: 0;
    width: 2px;
    margin-left: -1px;
    background: var(--text);
  }
  .loading {
    position: absolute;
    inset: 48% 20%;
    border-radius: 9px;
    background: var(--raised);
    animation: fade 0.8s ease-in-out infinite alternate;
  }
</style>
