<script lang="ts">
  // The strip with the whole project, which is also the scroll bar.
  import { onDestroy } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { paint } from "../lib/palette";
  import { drawOverview, prepare } from "./draw";
  import { forgetPaint, paintSoon } from "./frames";
  import { studio } from "./studio.svelte";
  import { waves } from "./waves.svelte";

  let { at, onwheel }: { at: number; onwheel: (event: WheelEvent) => void } = $props();

  const HEIGHT = 34;
  const { view } = studio;
  const picture = {};
  let canvas = $state<HTMLCanvasElement | null>(null);
  let width = $state(600);
  let held = $state(false);

  const whole = $derived(Math.max(studio.length, view.from + view.seen, 1));
  const scale = $derived(width / whole);
  const all = $derived(view.from < 0.001 && view.seen >= whole - 0.001);

  $effect(() => {
    void waves.version;
    const node = canvas;
    const tracks = studio.tracks.map((track) => ({ color: paint(track.color), clips: track.clips }));
    const [w, length] = [width, whole];
    if (node) paintSoon(picture, () => drawOverview(prepare(node, w, HEIGHT), tracks, length, w, HEIGHT));
  });
  onDestroy(() => forgetPaint(picture));

  function hold(event: PointerEvent) {
    if (event.button > 1) return;
    event.preventDefault();
    const node = event.currentTarget as HTMLElement;
    const { left } = node.getBoundingClientRect();
    // Held where it is grabbed. A press next to it brings it there first.
    const [length, seen] = [whole, view.seen];
    const moment = ((event.clientX - left) / width) * length;
    const inside = moment >= view.from && moment <= view.from + seen;
    const grip = inside ? moment - view.from : seen / 2;
    if (inside) view.stop();
    else view.push((moment - grip - view.from) * view.scale, true);
    held = true;
    const move = (event: PointerEvent) => {
      if (Math.abs(event.movementX) + Math.abs(event.movementY)) view.scroll(((event.clientX - left) / width) * length - grip);
    };
    node.setPointerCapture(event.pointerId);
    node.addEventListener("pointermove", move);
    node.addEventListener("lostpointercapture", () => (node.removeEventListener("pointermove", move), (held = false)), { once: true });
  }
</script>

<div class={["strip", { held }]} role="scrollbar" aria-controls="lanes" aria-valuenow={Math.round(view.from)} aria-label={t("studio.overview")} tabindex="-1" bind:clientWidth={width} onpointerdown={hold} {onwheel}>
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
  <span class={["window", { all }]} style:transform="translateX({view.from * scale}px)" style:width="{Math.max(10, view.seen * scale)}px"></span>
  <i style:transform="translateX({at * scale}px)"></i>
</div>

<style>
  .strip {
    position: relative;
    flex: 1;
    height: 34px;
    min-width: 0;
    border-radius: 9px;
    background: var(--pane);
    overflow: hidden;
    outline: none;
    touch-action: none;
    cursor: grab;
  }
  .held {
    cursor: grabbing;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
    opacity: 0.8;
  }
  .window {
    position: absolute;
    inset-block: 0;
    left: 0;
    will-change: transform;
    border-radius: 9px;
    background: color-mix(in srgb, var(--text) 9%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--faint);
  }
  .strip:hover .window,
  .held .window {
    background: color-mix(in srgb, var(--text) 15%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--dim);
  }
  .strip .all {
    display: none;
  }
  i {
    position: absolute;
    inset-block: 0;
    left: 0;
    will-change: transform;
    width: 1.5px;
    background: var(--text);
  }
</style>
