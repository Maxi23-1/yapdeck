<script lang="ts">
  // Everything about a mashup that can be chosen, and can also be left to the app.
  import Icon, { type IconName } from "../components/Icon.svelte";
  import Slider from "../components/Slider.svelte";
  import { clock, number, t, type Key } from "../lib/i18n.svelte";
  import { DROPS, PACES, WEAVES } from "./api";
  import { DROP_ICONS } from "./choices";
  import { percent } from "./time";
  import type { Choices } from "./wish";

  let { songs, choices = $bindable() }: { songs: { title: string; color: string }[]; choices: Choices } = $props();

  /** Those that may sing. One alone has the voice to itself, and none leaves only the music. */
  const heard = $derived(songs.flatMap((_, place) => (choices.muted.includes(place) || choices.voices === "none" ? [] : [place])));
  function hear(place: number, on: boolean) {
    const now = on ? [...heard, place] : heard.filter((other) => other !== place);
    const muted = songs.flatMap((_, other) => (now.includes(other) ? [] : [other]));
    const voices = !now.length ? "none" : now.length === 1 ? "one" : choices.voices === "none" || choices.voices === "one" ? null : choices.voices;
    choices = { ...choices, muted: now.length ? muted : [], voices, lead: now.length === 1 ? now[0] : null };
  }

  const LENGTHS = [60, 120, 180, 240];
</script>

{#snippet option(name: string, chosen: boolean, run: () => void, icon?: IconName, color?: string)}
  <button class={["chip", { tinted: color }]} aria-pressed={chosen} style:--color={color} onclick={run}>{#if icon}<Icon name={icon} size={16} />{/if}<span class="clip" dir="auto">{name}</span></button>
{/snippet}

{#snippet slide(key: "energy" | "effects" | "chaos", name: string, low: string, high: string)}
  {const value = $derived(choices[key])}
  <div class="line">
    <span class="name">{name}</span>
    <div class="slide">
      {@render option(t("dj.mash.auto"), value === null, () => (choices[key] = null))}
      <small>{low}</small>
      <div class={["grow", { unset: value === null }]}><Slider value={value ?? 0.5} label={name} text={value === null ? t("dj.mash.auto") : percent(value)} oninput={(next) => (choices[key] = next)} /></div>
      <small>{high}</small>
    </div>
  </div>
{/snippet}

<div class="options"><div class="lines">
  <div class="line">
    <span class="name">{t("dj.mash.voices")}</span>
    <div class="chips">
      {#each songs as song, place (place)}
        {const on = $derived(heard.includes(place))}
        {@render option(song.title, on, () => hear(place, !on), on ? "mic" : "micOff", song.color)}
      {:else}<span class="dim small-text">{t("dj.mash.songsFirst")}</span>{/each}
    </div>
  </div>
  {#if heard.length > 1}
    <div class="line">
      <span class="name">{t("dj.mash.singing")}</span>
      <div class="chips">
        {@render option(t("dj.mash.auto"), choices.voices === null, () => (choices.voices = null))}
        {@render option(t("dj.mash.turns"), choices.voices === "turns", () => (choices.voices = "turns"), "turns")}
        {@render option(t("dj.mash.together"), choices.voices === "together", () => (choices.voices = "together"), "people")}
      </div>
    </div>
  {/if}
  <div class="line full">
    <span class="name">{t("dj.mash.weave")}</span>
    <div class="chips">
      {@render option(t("dj.mash.auto"), choices.weave === null, () => (choices.weave = null))}
      {#each WEAVES as weave (weave)}{@render option(t(`dj.mash.weave.${weave}` as Key), choices.weave === weave, () => (choices.weave = weave))}{/each}
    </div>
  </div>
  <div class="line">
    <span class="name">{t("dj.mash.beat")}</span>
    <div class="chips">
      {@render option(t("dj.mash.auto"), choices.beat === null, () => (choices.beat = null))}
      {#each songs as song, place (place)}{@render option(song.title, choices.beat === place, () => (choices.beat = place), "drum", song.color)}{/each}
    </div>
  </div>
  <div class="line">
    <span class="name">{t("dj.length")}</span>
    <div class="chips">
      {@render option(t("dj.mash.auto"), choices.seconds === null, () => (choices.seconds = null))}
      {#each LENGTHS as seconds (seconds)}{@render option(clock(seconds), choices.seconds === seconds, () => (choices.seconds = seconds))}{/each}
    </div>
  </div>
  <div class="line">
    <span class="name">{t("editor.speed")}</span>
    <div class="chips">
      {@render option(t("dj.mash.auto"), choices.tempo === null, () => (choices.tempo = null))}
      {#each PACES as pace (pace)}{@render option(t(`dj.pace.${pace}` as Key), choices.tempo === pace, () => (choices.tempo = pace))}{/each}
    </div>
  </div>
  <div class="line">
    <span class="name">{t("dj.mash.drops")}</span>
    <div class="chips">
      {@render option(t("dj.mash.auto"), choices.drops === null, () => (choices.drops = null))}
      {#each [0, 1, 2, 3] as count (count)}{@render option(count ? number(count) : t("dj.mash.noDrops"), choices.drops === count, () => (choices.drops = count))}{/each}
    </div>
  </div>
  {#if choices.drops !== 0}
    <div class="line full">
      <span class="name">{t("dj.mash.dropKind")}</span>
      <div class="chips">
        {@render option(t("dj.mash.auto"), choices.dropKind === null, () => (choices.dropKind = null))}
        {#each DROPS as kind (kind)}{@render option(t(`dj.dropKind.${kind}` as Key), choices.dropKind === kind, () => (choices.dropKind = kind), DROP_ICONS[kind])}{/each}
      </div>
    </div>
  {/if}
  {@render slide("energy", t("dj.mash.energy"), t("dj.mash.calm"), t("dj.mash.intense"))}
  {@render slide("effects", t("dj.effects"), t("dj.mash.few"), t("dj.mash.many"))}
  {@render slide("chaos", t("dj.mash.chaos"), t("dj.mash.safe"), t("dj.mash.wild"))}
</div></div>

<style>
  .options {
    container: options / inline-size;
    animation: rise 0.22s var(--ease);
  }
  .lines {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px 26px;
    padding: 6px 6px 2px;
  }
  .line {
    display: grid;
    grid-template-columns: 104px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
    min-height: 32px;
  }
  .full {
    grid-column: 1 / -1;
  }
  .name {
    font-weight: 640;
    line-height: 17px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    min-width: 0;
  }
  .chip {
    gap: 6px;
    max-width: 210px;
    height: 32px;
    background: var(--raised);
    font-size: 13px;
  }
  .chip:hover {
    background: var(--hover);
  }
  .chip[aria-pressed="true"] {
    background: var(--solid);
  }
  .tinted[aria-pressed="true"] {
    background: var(--color);
    color: var(--ink);
  }
  .slide {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .slide small {
    flex: none;
    color: var(--dim);
    font-size: 12.5px;
    font-weight: 560;
  }
  .slide .grow {
    display: flex;
  }
  .unset {
    --tone: var(--hover);
    --knob: var(--faint);
  }
  @container options (max-width: 700px) {
    .lines {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  @container options (max-width: 400px) {
    .lines {
      gap: 14px;
      padding: 0;
    }
    .line {
      grid-template-columns: minmax(0, 1fr);
      gap: 7px;
    }
  }
</style>
