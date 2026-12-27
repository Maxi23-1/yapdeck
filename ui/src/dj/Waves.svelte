<script lang="ts">
  // Both songs, one above the other, moving past the same line. What is on the line is heard now.
  // Grab a wave to move the record by hand.
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import type { Section, Side } from "./api";
  import { COLORS, LETTERS, SIDES, act, decks } from "./decks.svelte";
  import { drawBeats, drawSections, drawWave, fit, paints, type View } from "./draw";

  let canvas = $state<HTMLCanvasElement>();
  const names = $derived.by((): Record<Section["label"], string> => ({
    intro: t("dj.part.intro"),
    verse: t("dj.part.verse"),
    build: t("dj.part.build"),
    peak: t("dj.part.peak"),
    break: t("dj.part.break"),
    outro: t("dj.part.outro"),
  }));
  const looks = $derived.by(() => {
    void [app.settings.theme, app.settings.accent];
    return COLORS.map(paints);
  });

  const GAP = 4;
  let shares = [1, 0];

  function gains(side: Side): number {
    const angle = decks.state.fader * (Math.PI / 2);
    return (side ? Math.sin(angle) : Math.cos(angle)) * decks.state.decks[side].volume;
  }

  function draw() {
    if (!canvas) return;
    const fitted = fit(canvas);
    if (!fitted) return;
    const { ctx, width, height } = fitted;
    const lane = (height - GAP) / 2;
    const middle = width / 2;
    const time = performance.now();
    for (const side of SIDES) {
      const deck = decks.state.decks[side];
      const paint = looks[side];
      const top = side * (lane + GAP);
      ctx.fillStyle = paint.back;
      ctx.beginPath();
      ctx.roundRect(0, top, width, lane, 14);
      ctx.fill();
      const picture = deck.track ? decks.pictures.get(deck.track) : undefined;
      if (!picture) continue;
      ctx.save();
      ctx.clip();
      // Songs that play in time are drawn in time: their beats have the same distance.
      const pace = Math.max(0.25, deck.tempo || 1);
      const scale = (decks.span / width) * pace;
      const at = decks.clocks[side].now(time);
      const view: View = { left: 0, top, width, height: lane, from: at - middle * scale, scale };
      if (deck.looped) {
        const [from, to] = deck.looped.map((edge) => (edge - view.from) / scale);
        ctx.fillStyle = COLORS[side];
        ctx.globalAlpha = 0.24;
        ctx.fillRect(from, top, to - from, lane);
        ctx.globalAlpha = 1;
      }
      // Quieter songs step back, but never out of sight.
      shares[side] += (gains(side) - shares[side]) * 0.2;
      ctx.globalAlpha = deck.playing || deck.touched ? 0.34 + 0.66 * Math.min(1, shares[side] * 1.42) : 0.62;
      const inner = { ...view, top: top + 8, height: lane - 16 };
      drawWave(ctx, picture.wave, picture.sheet.columns, inner, paint, deck.bands);
      ctx.globalAlpha = 1;
      drawBeats(ctx, picture.sheet, view, paint);
      drawSections(ctx, picture.sheet.sections, view, COLORS[side], names);
      deck.cues.forEach((cue, index) => {
        if (cue === null) return;
        const x = (cue - view.from) / scale;
        if (x < -20 || x > width) return;
        ctx.fillStyle = paint.text;
        ctx.fillRect(x, top, 2, lane);
        ctx.beginPath();
        ctx.roundRect(x, top + lane - 17, 17, 17, [0, 6, 0, 0]);
        ctx.fill();
        ctx.fillStyle = paint.back;
        ctx.font = "700 11px 'Onest Variable', sans-serif";
        ctx.textBaseline = "middle";
        ctx.fillText(String(index + 1), x + 5.5, top + lane - 8);
      });
      ctx.restore();
      // The needle.
      ctx.fillStyle = paint.text;
      ctx.fillRect(middle - 1, side * (lane + GAP), 2, side ? lane : lane + GAP);
    }
  }

  onMount(() => {
    let frame = 0;
    const loop = () => {
      draw();
      frame = requestAnimationFrame(loop);
    };
    loop();
    return () => cancelAnimationFrame(frame);
  });

  // A hand on the record

  let held: { side: Side; x: number; moved: boolean; id: number } | null = null;

  function down(event: PointerEvent) {
    if (event.button !== 0 || !canvas) return;
    const box = canvas.getBoundingClientRect();
    const side: Side = event.clientY - box.top < box.height / 2 ? 0 : 1;
    if (!decks.state.decks[side].track) return;
    held = { side, x: event.clientX, moved: false, id: event.pointerId };
    canvas.setPointerCapture(event.pointerId);
    act({ do: "touch", deck: side });
  }

  function move(event: PointerEvent) {
    if (!held || !canvas || event.pointerId !== held.id) return;
    const way = event.clientX - held.x;
    if (!way) return;
    held.x = event.clientX;
    held.moved = true;
    const scale = (decks.span / canvas.clientWidth) * Math.max(0.25, decks.state.decks[held.side].tempo || 1);
    act({ do: "drag", deck: held.side, by: -way * scale });
  }

  function up() {
    if (!held) return;
    act({ do: "letGo", deck: held.side, slip: decks.state.decks[held.side].playing });
    held = null;
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    decks.setSpan(decks.span * 1.0016 ** event.deltaY);
  }
</script>

<div class="waves" dir="ltr">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <canvas bind:this={canvas} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onwheel={wheel}></canvas>
  {#each SIDES as side (side)}
    {const deck = $derived(decks.state.decks[side])}
    <div class={["lane", { over: decks.dragged?.over === side }]} data-deck={side} style:--color={COLORS[side]}>
      {#if decks.loading[side] || (deck.track && !decks.pictures.has(deck.track))}
        <p><span class="spin"><Icon name="reset" size={16} /></span>{t("dj.listening")}</p>
      {:else if !deck.track}
        <p>{t("dj.dropHere", { deck: LETTERS[side] })}</p>
      {/if}
    </div>
  {/each}
</div>

<style>
  .waves {
    position: relative;
    flex: none;
    height: var(--waves, 172px);
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
    border-radius: 14px;
    cursor: grab;
    touch-action: none;
  }
  canvas:active {
    cursor: grabbing;
  }
  .lane {
    position: absolute;
    inset: 0 0 calc(50% + 2px);
    display: grid;
    place-items: center;
    border-radius: 14px;
    pointer-events: none;
  }
  .lane:last-child {
    inset: calc(50% + 2px) 0 0;
  }
  .over {
    box-shadow: inset 0 0 0 3px var(--color);
  }
  p {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 14px;
    border-radius: 99px;
    background: var(--pane);
    color: var(--dim);
    font-weight: 560;
  }
  .spin {
    animation: spin 0.9s linear infinite;
  }
</style>
