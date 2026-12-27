<script lang="ts">
  // The record on the deck, with one of the creatures on its label. Turn it to scratch.
  import type { Look } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import Yapper from "../components/Yapper.svelte";
  import type { Side } from "./api";
  import { COLORS, act, decks } from "./decks.svelte";

  let { side, size = 84 }: { side: Side; size?: number } = $props();

  let node = $state<HTMLElement>();
  const deck = $derived(decks.state.decks[side]);
  const level = $derived(deck.playing ? Math.min(1, deck.level * 1.3) : 0);

  const BODIES = ["blob", "round", "square", "tall", "wide", "ghost", "bot", "drop", "cloud", "bean", "hex"];
  const EYES = ["dots", "big", "sleepy", "wink", "star", "visor", "cyclops", "three"];
  const MOUTHS = ["smile", "open", "small", "fangs", "flat"];
  const TOPS = ["none", "ears", "antenna", "horns", "mohawk", "bolt"];
  /** Every song has its own, and always the same one. */
  const look = $derived.by((): Look => {
    let seed = 7;
    for (const letter of deck.track ?? "") seed = (seed * 31 + letter.charCodeAt(0)) >>> 0;
    const pick = (list: string[]) => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      return list[(seed >>> 16) % list.length];
    };
    return { body: pick(BODIES), eyes: pick(EYES), mouth: pick(MOUTHS), top: pick(TOPS) } as Look;
  });

  /** Degrees in a second: 33 and a third turns in a minute. */
  const TURN = 200;
  $effect(() => {
    if (!node || !deck.track) return;
    const disc = node;
    let frame = 0;
    const spin = () => {
      disc.style.transform = `rotate(${((decks.clocks[side].now() * TURN) % 360).toFixed(1)}deg)`;
      if (deck.playing || deck.touched) frame = requestAnimationFrame(spin);
    };
    spin();
    return () => cancelAnimationFrame(frame);
  });

  let last = 0;
  let holding = false;
  const angleOf = (event: PointerEvent) => {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return (Math.atan2(event.clientY - box.top - box.height / 2, event.clientX - box.left - box.width / 2) * 180) / Math.PI;
  };

  function down(event: PointerEvent) {
    if (event.button !== 0 || !deck.track) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    last = angleOf(event);
    holding = true;
    act({ do: "touch", deck: side });
  }
  function move(event: PointerEvent) {
    if (!holding) return;
    const now = angleOf(event);
    const way = ((now - last + 540) % 360) - 180;
    last = now;
    if (way) act({ do: "drag", deck: side, by: way / TURN });
  }
  function up() {
    if (!holding) return;
    holding = false;
    act({ do: "letGo", deck: side, slip: deck.playing });
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class={["disc", { empty: !deck.track }]}
  style:--size="{size}px"
  style:--color={COLORS[side]}
  title={deck.track ? t("dj.scratch") : undefined}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
>
  <div class="vinyl" bind:this={node}>
    <i></i>
    <span class="label">{#if deck.track}<Yapper {look} color={COLORS[side]} open={level} />{/if}</span>
  </div>
</div>

<style>
  .disc {
    flex: none;
    width: var(--size);
    height: var(--size);
    border-radius: 50%;
    touch-action: none;
    cursor: grab;
  }
  .disc:active {
    cursor: grabbing;
  }
  .vinyl {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    border-radius: 50%;
    background: repeating-radial-gradient(circle, #17181b 0 1.5px, #24262a 1.5px 3px);
    box-shadow: inset 0 0 0 1.5px #2e3036;
  }
  /* The mark that shows how it turns. */
  i {
    position: absolute;
    top: 3px;
    width: 4px;
    height: 15%;
    border-radius: 3px;
    background: var(--color);
  }
  .label {
    display: grid;
    place-items: center;
    width: 56%;
    height: 56%;
    padding: 6% 6% 0;
    border-radius: 50%;
    background: var(--color);
    overflow: hidden;
  }
  .empty {
    cursor: default;
    opacity: 0.45;
  }
  .empty .label {
    background: var(--hover);
  }
</style>
