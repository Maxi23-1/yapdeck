<script lang="ts">
  // How fast one song is, always in sight. Its own speed is in the middle.
  import Icon from "../components/Icon.svelte";
  import { number, t } from "../lib/i18n.svelte";
  import type { Side } from "./api";
  import { act, decks } from "./decks.svelte";
  import { Held } from "./held.svelte";
  import { LETTERS } from "./rules";

  let { side }: { side: Side } = $props();

  /** As far as it goes, both ways. */
  const MOST = 2;
  const deck = $derived(decks.state.decks[side]);
  const held = new Held();
  const speed = $derived(held.over(deck.tempo));
  const name = $derived(`${t("editor.speed")} ${LETTERS[side]}`);
  /** Even steps for the ear, from 0 to 1. */
  const at = $derived(Math.min(1, Math.max(0, 0.5 + Math.log(speed) / Math.log(MOST) / 2)));

  function set(value: number) {
    held.set(value);
    act({ do: "tempo", deck: side, value });
  }

  function move(input: HTMLInputElement) {
    // Pulls towards its own speed.
    const near = Math.abs(input.valueAsNumber - 0.5) < 0.018;
    if (near) input.value = "0.5";
    set(near ? 1 : MOST ** (input.valueAsNumber * 2 - 1));
  }

  function key(event: KeyboardEvent) {
    const steps = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
    if (!steps) return;
    event.preventDefault();
    set(Math.min(MOST, Math.max(1 / MOST, Math.round(speed * 100 + steps) / 100)));
  }
</script>

<div class="line speed" title="{name}  ·  {number(speed, 2)}×">
  <button disabled={!deck.track || Math.abs(speed - 1) < 0.004} aria-label="{t('dj.toNormal')}: {name}" title={t("dj.toNormal")} onclick={() => set(1)}><Icon name="gauge" size={17} /></button>
  <span style:--from={Math.min(at, 0.5)} style:--to={Math.max(at, 0.5)}>
    <b></b><u></u>
    <input type="range" min="0" max="1" step="0.002" value={at} aria-label={name} aria-valuetext="{number(speed, 2)}×" oninput={(event) => move(event.currentTarget)} onkeydown={key} ondblclick={() => set(1)} />
  </span>
  <output class="num">{number(speed, 2)}×</output>
</div>

<style>
  b {
    clip-path: inset(0 calc((1 - var(--to)) * 100%) 0 calc(var(--from) * 100%) round 3px);
    background: var(--color);
  }
  u {
    position: absolute;
    top: 5px;
    bottom: 5px;
    left: calc(50% - 1px);
    width: 2px;
    border-radius: 2px;
    background: var(--faint);
  }
</style>
