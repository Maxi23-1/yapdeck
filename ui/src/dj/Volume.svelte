<script lang="ts">
  // How loud one song is. The mixer in the middle has a slider of its own for the same.
  import Icon from "../components/Icon.svelte";
  import { number, t } from "../lib/i18n.svelte";
  import type { Side } from "./api";
  import { act, decks } from "./decks.svelte";
  import { isOn, placeOf, slides } from "./loud";
  import { LETTERS } from "./rules";

  let { side }: { side: Side } = $props();

  const deck = $derived(decks.state.decks[side]);
  const name = $derived(`${t("dj.volume")} ${LETTERS[side]}`);
  const set = (value: number) => act({ do: "volume", deck: side, value });
  const slider = slides(set);
  /** Where it goes back to after being silent. */
  let before = 1;

  function mute() {
    if (isOn(deck.volume)) before = deck.volume;
    set(isOn(deck.volume) ? 0 : before);
  }
</script>

<div class="line volume" title="{name}  ·  {number(deck.volume * 100)}%">
  <button aria-label={t(isOn(deck.volume) ? "dj.mute" : "dj.unmute", { deck: LETTERS[side] })} aria-pressed={!isOn(deck.volume)} onclick={mute}><Icon name={isOn(deck.volume) ? "speaker" : "speakerOff"} size={17} /></button>
  <span class="boost" style:--at={placeOf(deck.volume)}>
    <b></b><i style:transform="scaleX({Math.min(1, Math.sqrt(deck.level))})"></i>
    <input {...slider} value={placeOf(deck.volume)} aria-label={name} aria-valuetext="{number(deck.volume * 100)}%" />
  </span>
  <output class={["num", { more: deck.volume > 1 }]}>{number(deck.volume * 100)}%</output>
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
  /* 100% is in the middle. */
  .boost::after {
    content: "";
    position: absolute;
    inset: 4px calc(50% - 1px);
    border-radius: 2px;
    background: var(--faint);
    pointer-events: none;
  }
  .more {
    color: var(--color);
  }
</style>
