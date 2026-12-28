<script lang="ts">
  // What it should be like. A card is enough, and everything else can be left to the app.
  import Icon from "../components/Icon.svelte";
  import Yapper from "../components/Yapper.svelte";
  import { describe } from "../lib/state.svelte";
  import { t, type Key } from "../lib/i18n.svelte";
  import { PRESETS } from "./api";
  import { COLORS, decks } from "./decks.svelte";
  import { made, make, mash, untouched } from "./maker.svelte";
  import MashupOptions from "./MashupOptions.svelte";
  import { news } from "./news.svelte";
  import { CHARACTERS } from "./presets";
  import { takes } from "./time";

  const songs = $derived(mash.songs.map((id, place) => ({ title: decks.byId.get(id)?.title ?? "", color: COLORS[place] })));
  const ready = $derived(mash.songs.length >= 2);
  const { choices } = $derived(mash);
  const changed = $derived(JSON.stringify(choices) !== JSON.stringify(untouched()));
  let more = $state(false);
</script>

<div class="setup">
  <div class="cards" role="radiogroup" aria-label={t("dj.mash.presets")} data-tour="mashup.presets">
    {#each PRESETS as preset (preset)}
      {const { color, look } = CHARACTERS[preset]}
      <button role="radio" aria-checked={mash.preset === preset} style:--color={color} onclick={() => (mash.preset = preset)}>
        <span class="who"><Yapper {look} {color} open={mash.preset === preset ? 0.7 : 0} /></span>
        <strong>{t(`dj.preset.${preset}` as Key)}</strong>
        <small>{t(`dj.presetNote.${preset}` as Key)}</small>
      </button>
    {/each}
  </div>

  {#if more}
    <MashupOptions {songs} bind:choices={mash.choices} />
  {/if}

  <footer>
    <button class="btn bare" aria-expanded={more} onclick={() => (more = !more)}><span class={["arrow", { more }]}><Icon name="chevron" /></span>{t("dj.mash.more")}{#if changed && !more}<i></i>{/if}</button>
    {#if changed}<button class="btn bare" onclick={() => (mash.choices = untouched())}><Icon name="reset" />{t("action.reset")}</button>{/if}
    {#if made()}<button class="btn bare" onclick={() => (mash.changing = false)}><Icon name="back" />{t("dj.mash.back")}</button>{/if}
    <span class="grow"></span>
    <span class={["note", { bad: news.state.failed }]} aria-live="polite">{news.state.failed ? describe({ kind: news.state.failed }) : !ready ? t("dj.mash.needTwo") : mash.guess !== null ? takes(mash.guess) : ""}</span>
    <button class="go" disabled={!ready} onclick={() => make()}>{t(made() ? "dj.mash.remake" : "dj.mash.make")}</button>
  </footer>
</div>

<style>
  .setup {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 12px;
    border-radius: 24px;
    background: var(--pane);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(8, minmax(0, 1fr));
    gap: 7px;
  }
  .cards button {
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    min-width: 0;
    min-height: 152px;
    padding: 10px 12px 12px;
    border-radius: 18px;
    background: var(--raised);
    transition: background 0.16s, color 0.16s, transform 0.16s var(--ease);
  }
  .cards button:hover {
    background: color-mix(in srgb, var(--color) 24%, var(--raised));
  }
  .cards button:active {
    transform: scale(0.96);
  }
  .cards [aria-checked="true"],
  .cards [aria-checked="true"]:hover {
    background: var(--color);
    color: var(--ink);
  }
  .who {
    width: 60px;
    height: 60px;
    margin-bottom: auto;
    transition: transform 0.3s var(--ease);
  }
  .cards button:hover .who {
    transform: rotate(-7deg) scale(1.06);
  }
  .cards [aria-checked="true"] .who,
  .cards [aria-checked="true"]:hover .who {
    transform: scale(1.1) rotate(4deg);
    transform-origin: left center;
  }
  .cards strong {
    margin-top: 6px;
    font-size: 15.5px;
    font-weight: 720;
    line-height: 19px;
    overflow-wrap: anywhere;
  }
  .cards small {
    min-height: 32px;
    margin-top: 1px;
    color: var(--dim);
    font-size: 12.5px;
    font-weight: 540;
    line-height: 16px;
  }
  .cards [aria-checked="true"] small {
    color: inherit;
    opacity: 0.8;
  }
  footer {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }
  footer .btn {
    padding: 0 12px;
  }
  footer i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
  }
  .arrow {
    transition: transform 0.2s var(--ease);
  }
  .arrow.more {
    transform: rotate(180deg);
  }
  .note {
    margin-inline-end: 10px;
    color: var(--dim);
    font-weight: 580;
    text-align: end;
  }
  .bad {
    color: var(--bad);
  }
  .go {
    height: 56px;
    padding: 0 34px;
    border-radius: 18px;
    background: var(--accent);
    color: var(--ink);
    font-size: 20px;
    font-weight: 770;
    letter-spacing: -0.015em;
    text-align: center;
    transition: transform 0.14s var(--ease);
  }
  .go:hover {
    transform: scale(1.03);
  }
  .go:active {
    transform: scale(0.97);
  }
  .go:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
  @media (max-width: 1060px) {
    .cards {
      grid-template-columns: repeat(4, minmax(0, 1fr));
    }
    .cards button {
      min-height: 124px;
    }
    .who {
      width: 48px;
      height: 48px;
    }
  }
  @media (max-width: 1060px) and (max-height: 640px) {
    .cards button {
      display: grid;
      grid-template-columns: 42px minmax(0, 1fr);
      align-content: center;
      align-items: center;
      column-gap: 8px;
      min-height: 72px;
      padding: 6px 8px;
    }
    .who {
      grid-row: span 2;
      width: 40px;
      height: 40px;
      margin: 0;
    }
    .cards strong {
      align-self: end;
      margin: 0;
      font-size: 14px;
      line-height: 16px;
    }
    .cards small {
      align-self: start;
      min-height: 0;
      font-size: 12px;
      line-height: 14px;
    }
  }
</style>
