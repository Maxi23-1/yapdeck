<script lang="ts">
  // The whole song at a glance. Click to go there.
  import { clock, t } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import type { Side } from "./api";
  import { COLORS, act, decks } from "./decks.svelte";
  import { drawWave, fit, paints } from "./draw";

  let { side }: { side: Side } = $props();

  let canvas = $state<HTMLCanvasElement>();
  let width = $state(0);
  let needle = $state<HTMLElement>();
  let hover = $state<number | null>(null);

  const deck = $derived(decks.state.decks[side]);
  const picture = $derived(deck.track ? decks.pictures.get(deck.track) : undefined);
  const length = $derived(picture?.sheet.duration ?? 0);

  $effect(() => {
    void [width, app.settings.theme];
    const fitted = canvas && fit(canvas);
    if (!fitted || !picture) return;
    const { ctx, width: wide, height } = fitted;
    const paint = paints(COLORS[side]);
    const view = { left: 0, top: 3, width: wide, height: height - 9, from: 0, scale: length / wide };
    drawWave(ctx, picture.wave, picture.sheet.columns, view, paint, [1, 1, 1], "bottom");
    // How strong each part is.
    for (const section of picture.sheet.sections) {
      ctx.globalAlpha = 0.16 + 0.84 * section.energy ** 2;
      ctx.fillStyle = COLORS[side];
      ctx.beginPath();
      ctx.roundRect(section.from / view.scale, height - 4, Math.max(2, (section.to - section.from) / view.scale - 2), 4, 2);
      ctx.fill();
    }
  });

  // Moves by itself, so that nothing else is drawn again.
  $effect(() => {
    if (!needle || !length) return;
    const mark = needle;
    const place = () => (mark.style.transform = `translateX(${(Math.min(1, Math.max(0, decks.clocks[side].now() / length)) * width).toFixed(1)}px)`);
    place();
    const timer = setInterval(place, 66);
    return () => clearInterval(timer);
  });

  const secondAt = (event: PointerEvent) => {
    const box = canvas!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * length;
  };
</script>

<div class="overview" dir="ltr" bind:clientWidth={width} style:--color={COLORS[side]}>
  <canvas bind:this={canvas}></canvas>
  {#if length}
    <i bind:this={needle}></i>
    <button
      aria-label={t("action.seek")}
      onpointerdown={(event) => act({ do: "seek", deck: side, at: secondAt(event) })}
      onpointermove={(event) => (hover = secondAt(event))}
      onpointerleave={() => (hover = null)}
    ></button>
    {#if hover !== null}<span class="num" style:left="{(hover / length) * 100}%">{clock(hover)}</span>{/if}
  {/if}
</div>

<style>
  .overview {
    position: relative;
    height: 40px;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
  i {
    position: absolute;
    inset: 0 auto 0 -1px;
    width: 2px;
    border-radius: 2px;
    background: var(--text);
    box-shadow: 0 0 0 2px var(--pane);
    pointer-events: none;
  }
  button {
    position: absolute;
    inset: 0;
    width: 100%;
  }
  span {
    position: absolute;
    bottom: calc(100% + 2px);
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--solid);
    color: var(--on-solid);
    font-size: 12px;
    font-weight: 640;
    transform: translateX(-50%);
    pointer-events: none;
    z-index: 3;
  }
</style>
