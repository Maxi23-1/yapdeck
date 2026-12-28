<script lang="ts">
  // How loud one song is. The mixer in the middle has a slider of its own for the same.
  import Icon from "../components/Icon.svelte";
  import { number, t } from "../lib/i18n.svelte";
  import type { Side } from "./api";
  import { act, decks } from "./decks.svelte";
  import { LETTERS } from "./rules";

  let { side }: { side: Side } = $props();

  const deck = $derived(decks.state.decks[side]);
  const name = $derived(`${t("dj.volume")} ${LETTERS[side]}`);
  const set = (value: number) => act({ do: "volume", deck: side, value });
  /** Where it goes back to after being silent. */
  let before = 1;

  function mute() {
    if (deck.volume > 0.01) before = deck.volume;
    set(deck.volume > 0.01 ? 0 : before);
  }
</script>

<div class="line volume" title="{name}  ·  {number(deck.volume * 100)}%">
  <button aria-label={t(deck.volume > 0.01 ? "dj.mute" : "dj.unmute", { deck: LETTERS[side] })} aria-pressed={deck.volume <= 0.01} onclick={mute}><Icon name={deck.volume > 0.01 ? "speaker" : "speakerOff"} size={17} /></button>
  <span style:--at={deck.volume}>
    <b></b><i style:transform="scaleX({Math.min(1, Math.sqrt(deck.level))})"></i>
    <input type="range" min="0" max="1" step="0.01" value={deck.volume} aria-label={name} oninput={(event) => set(event.currentTarget.valueAsNumber)} ondblclick={() => set(1)} />
  </span>
  <output class="num">{number(deck.volume * 100)}%</output>
</div>

<style>
  b {
    clip-path: inset(0 calc((1 - var(--at)) * 100%) 0 0 round 9px);
    background: color-mix(in srgb, var(--color) 40%, var(--hover));
  }
  i {
    background: var(--color);
    transform-origin: left;
    transition: transform 0.06s linear;
  }
</style>
