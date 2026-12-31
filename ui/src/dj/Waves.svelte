<script lang="ts">
  // The songs, one above the other, moving past the same line. What is on the line is heard now.
  // Grab a wave to move the record by hand.
  import { untrack } from "svelte";
  import Icon from "../components/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import type { Section, Side } from "./api";
  import { COLORS, decks, grab } from "./decks.svelte";
  import { drawBeats, drawSections, drawWave, fit, paints, type View } from "./draw";
  import { painted, wake } from "./frames";
  import { steps, type Hand } from "./hand";
  import { LETTERS, share } from "./rules";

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
  const shares = [1, 0, 0, 0];
  /** The deck whose lane is there, and where the lane is, as parts of the height. */
  const place = (side: Side, count = decks.sides.length) => ({ top: `calc(${(side / count) * 100}% + ${(side / count) * GAP}px)`, height: `calc(${100 / count}% - ${(GAP * (count - 1)) / count}px)` });
  let held = $state<Side | null>(null);

  function draw(time: number) {
    if (!canvas) return;
    const fitted = fit(canvas);
    if (!fitted) return;
    const { ctx, width, height } = fitted;
    const lane = (height - GAP * (decks.sides.length - 1)) / decks.sides.length;
    const slim = lane < 48;
    const middle = width / 2;
    let more = false;
    for (const side of decks.sides) {
      const deck = decks.state.decks[side];
      const paint = looks[side];
      const top = side * (lane + GAP);
      ctx.fillStyle = paint.back;
      ctx.beginPath();
      ctx.roundRect(0, top, width, lane, slim ? 10 : 14);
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
      const { weave } = decks.state;
      const wanted = weave ? Number(weave.parts.includes(side)) : share(side, decks.state.fader) * Math.min(1, deck.volume);
      shares[side] += (wanted - shares[side]) * 0.2;
      if (decks.clocks[side].busy(time) || Math.abs(wanted - shares[side]) > 0.01) more = true;
      ctx.globalAlpha = deck.playing || deck.touched ? 0.34 + 0.66 * Math.min(1, shares[side] * 1.42) : 0.62;
      const inner = slim ? { ...view, top: top + 4, height: lane - 8 } : { ...view, top: top + 8, height: lane - 16 };
      drawWave(ctx, picture.wave, picture.sheet.columns, inner, paint, deck.bands);
      ctx.globalAlpha = 1;
      drawBeats(ctx, picture.sheet, view, paint);
      drawSections(ctx, picture.sheet.sections, view, COLORS[side], names, slim);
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
      ctx.fillRect(middle - 1, top - (side ? GAP : 0), 2, lane + (side ? GAP : 0));
      if (side !== held) continue;
      ctx.strokeStyle = COLORS[side];
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.roundRect(1.5, top + 1.5, width - 3, lane - 3, slim ? 9 : 13);
      ctx.stroke();
    }
    return more;
  }

  let [wide, high] = $state([0, 0]);
  $effect(() => {
    void [looks, names, decks.span, decks.sides, decks.state, decks.pictures.size, held, wide, high];
    untrack(wake);
  });

  // A hand on the record

  let hand: Hand | null = null;
  let [last, finger] = [0, 0];

  function down(event: PointerEvent) {
    if (event.button !== 0 || !canvas || hand) return;
    const box = canvas.getBoundingClientRect();
    const count = decks.sides.length;
    const side = Math.min(count - 1, Math.max(0, Math.floor(((event.clientY - box.top) / box.height) * count))) as Side;
    if (!decks.state.decks[side].track) return;
    [last, finger] = [event.clientX, event.pointerId];
    canvas.setPointerCapture(finger);
    held = side;
    hand = grab(side);
  }

  function move(event: PointerEvent) {
    if (!hand || !canvas || held === null || event.pointerId !== finger) return;
    // Seconds in a pixel, as it is drawn.
    const scale = (decks.span / canvas.clientWidth) * Math.max(0.25, decks.state.decks[held].tempo || 1);
    for (const step of steps(event)) {
      hand.move((last - step.clientX) * scale, step.timeStamp);
      last = step.clientX;
    }
  }

  function up(event: PointerEvent) {
    if (event.pointerId !== finger) return;
    hand?.release(event.timeStamp);
    hand = held = null;
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    decks.setSpan(decks.span * 1.0016 ** event.deltaY);
  }
</script>

<div class="waves" dir="ltr" bind:clientWidth={wide} bind:clientHeight={high}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <canvas bind:this={canvas} class={{ held: held !== null }} {@attach () => painted(draw)} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onlostpointercapture={up} onwheel={wheel}></canvas>
  {#each decks.sides as side (side)}
    {const { top, height } = $derived(place(side))}
    {const deck = $derived(decks.state.decks[side])}
    <div class={["lane", { over: decks.dragged?.over === side }]} data-deck={side} style:--color={COLORS[side]} style:top style:height>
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
  .held {
    cursor: grabbing;
  }
  .lane {
    position: absolute;
    inset-inline: 0;
    display: grid;
    place-items: center;
    border-radius: 14px;
    pointer-events: none;
  }
  .over {
    box-shadow: inset 0 0 0 3px var(--color);
  }
  p {
    display: flex;
    align-items: center;
    gap: 9px;
    max-height: 100%;
    padding: 4px 14px;
    border-radius: 99px;
    background: var(--pane);
    color: var(--dim);
    font-weight: 560;
  }
  .spin {
    animation: spin 0.9s linear infinite;
  }
</style>
