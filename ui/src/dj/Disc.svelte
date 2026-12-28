<script lang="ts">
  // The record on the deck, with one of the creatures on its label. Turn it to scratch, throw it to
  // let it fly. While it is held it does exactly what the hand does.
  import type { Look } from "../lib/api";
  import { clock, t } from "../lib/i18n.svelte";
  import Yapper from "../components/Yapper.svelte";
  import type { Side } from "./api";
  import { COLORS, act, decks, grab } from "./decks.svelte";
  import { painted } from "./frames";
  import { steps, turned, type Hand } from "./hand";
  import { LETTERS } from "./rules";

  let { side }: { side: Side } = $props();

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
  const spinning = (vinyl: HTMLElement) =>
    painted((time) => {
      const clock = decks.clocks[side];
      vinyl.style.transform = `rotate(${((clock.now(time) * TURN) % 360).toFixed(2)}deg)`;
      return clock.busy(time);
    });

  let holding = $state(false);
  let hand: Hand | null = null;
  let middle = { x: 0, y: 0, radius: 1 };
  let last: [number, number] = [0, 0];
  const from = (event: PointerEvent): [number, number] => [event.clientX - middle.x, event.clientY - middle.y];

  function down(event: PointerEvent) {
    if (event.button !== 0 || !deck.track || hand) return;
    const node = event.currentTarget as HTMLElement;
    const box = node.getBoundingClientRect();
    middle = { x: box.left + box.width / 2, y: box.top + box.height / 2, radius: box.width / 2 };
    node.setPointerCapture(event.pointerId);
    last = from(event);
    hand = grab(side);
    holding = true;
  }
  function move(event: PointerEvent) {
    if (!hand) return;
    for (const step of steps(event)) {
      const now = from(step);
      hand.move(turned(last, now, middle.radius) / TURN, step.timeStamp);
      last = now;
    }
  }
  function up(event: PointerEvent) {
    hand?.release(event.timeStamp);
    hand = null;
    holding = false;
  }

  function key(event: KeyboardEvent) {
    const beats = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -16, PageUp: 16 }[event.key];
    if (!beats || !deck.track) return;
    event.preventDefault();
    act({ do: "skip", deck: side, beats });
  }
</script>

<div
  class={["disc", { empty: !deck.track, holding }]}
  style:--color={COLORS[side]}
  role="slider"
  tabindex={deck.track ? 0 : -1}
  aria-label="{t('dj.disc')} {LETTERS[side]}"
  aria-valuemin={0}
  aria-valuemax={Math.round(decks.on[side]?.duration ?? 0)}
  aria-valuenow={Math.round(deck.at)}
  aria-valuetext={clock(deck.at)}
  aria-disabled={!deck.track}
  title={deck.track && !holding ? t("dj.scratch") : undefined}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onlostpointercapture={up}
  onkeydown={key}
>
  <div class="vinyl" {@attach spinning}>
    <i></i><i class="far"></i>
    <span class="label">{#if deck.track}<Yapper {look} color={COLORS[side]} open={level} />{/if}</span>
  </div>
</div>

<style>
  .disc {
    position: relative;
    flex: none;
    width: var(--disc, 104px);
    aspect-ratio: 1;
    border-radius: 50%;
    touch-action: none;
    cursor: grab;
  }
  /* A little more than what is seen can be grabbed. */
  .disc::before {
    content: "";
    position: absolute;
    inset: -7px;
    border-radius: 50%;
  }
  .holding {
    cursor: grabbing;
  }
  .disc::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: 50%;
    box-shadow: 0 0 0 0 var(--color);
    transition: box-shadow 0.14s var(--ease);
    pointer-events: none;
  }
  .holding::after {
    box-shadow: 0 0 0 3px var(--color);
  }
  .vinyl {
    position: relative;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    border-radius: 50%;
    background: repeating-radial-gradient(circle, #17181b 0 1.5px, #292b30 1.5px 3px);
    will-change: transform;
  }
  /* The marks that show how it turns. */
  i {
    position: absolute;
    top: 3%;
    width: 4%;
    min-width: 4px;
    height: 16%;
    border-radius: 9px;
    background: var(--color);
  }
  .far {
    top: auto;
    bottom: 3%;
    height: 7%;
    opacity: 0.45;
  }
  .label {
    display: grid;
    place-items: center;
    width: 54%;
    height: 54%;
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
  .empty i {
    background: var(--hover);
  }
</style>
