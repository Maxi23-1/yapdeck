<script lang="ts">
  // What it should be like. A card is enough, and everything else can be left to the app.
  import Icon, { type IconName } from "../components/Icon.svelte";
  import Slider from "../components/Slider.svelte";
  import Yapper from "../components/Yapper.svelte";
  import { describe } from "../lib/state.svelte";
  import { clock, number, t, type Key } from "../lib/i18n.svelte";
  import { DROPS, PACES, PRESETS, type Side } from "./api";
  import { DROP_ICONS } from "./choices";
  import { COLORS, decks } from "./decks.svelte";
  import { made, make, mash, untouched } from "./maker.svelte";
  import { news } from "./news.svelte";
  import { CHARACTERS } from "./presets";
  import { percent, takes } from "./time";

  const songs = $derived(mash.songs.map((id) => decks.byId.get(id)));
  const ready = $derived(mash.songs.length >= 2);
  const { choices } = $derived(mash);
  const changed = $derived(JSON.stringify(choices) !== JSON.stringify(untouched()));
  let more = $state(false);

  /** Those that may sing. One alone has the voice to itself, and none leaves only the music. */
  const heard = $derived(mash.songs.flatMap((_, place) => (choices.muted.includes(place) || choices.voices === "none" ? [] : [place])));
  function hear(place: number, on: boolean) {
    const now = on ? [...heard, place] : heard.filter((other) => other !== place);
    const muted = mash.songs.flatMap((_, other) => (now.includes(other) ? [] : [other]));
    const voices = !now.length ? "none" : now.length === 1 ? "one" : choices.voices === "none" || choices.voices === "one" ? null : choices.voices;
    mash.choices = { ...choices, muted: now.length ? muted : [], voices, lead: now.length === 1 ? now[0] : null };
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
      {@render option(t("dj.mash.auto"), value === null, () => (mash.choices[key] = null))}
      <small>{low}</small>
      <div class={["grow", { unset: value === null }]}><Slider value={value ?? 0.5} label={name} text={value === null ? t("dj.mash.auto") : percent(value)} oninput={(next) => (mash.choices[key] = next)} /></div>
      <small>{high}</small>
    </div>
  </div>
{/snippet}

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
    <div class="options">
      <div class="line">
        <span class="name">{t("dj.mash.voices")}</span>
        <div class="chips">
          {#each songs as song, place (mash.songs[place])}
            {const on = $derived(heard.includes(place))}
            {@render option(song?.title ?? "", on, () => hear(place, !on), on ? "mic" : "micOff", COLORS[place as Side])}
          {:else}<span class="dim small-text">{t("dj.mash.songsFirst")}</span>{/each}
        </div>
      </div>
      {#if heard.length > 1}
        <div class="line">
          <span class="name">{t("dj.mash.singing")}</span>
          <div class="chips">
            {@render option(t("dj.mash.auto"), choices.voices === null, () => (mash.choices.voices = null))}
            {@render option(t("dj.mash.turns"), choices.voices === "turns", () => (mash.choices.voices = "turns"), "turns")}
            {@render option(t("dj.mash.together"), choices.voices === "together", () => (mash.choices.voices = "together"), "people")}
          </div>
        </div>
      {/if}
      <div class="line">
        <span class="name">{t("dj.mash.beat")}</span>
        <div class="chips">
          {@render option(t("dj.mash.auto"), choices.beat === null, () => (mash.choices.beat = null))}
          {#each songs as song, place (mash.songs[place])}{@render option(song?.title ?? "", choices.beat === place, () => (mash.choices.beat = place), "drum", COLORS[place as Side])}{/each}
        </div>
      </div>
      <div class="line">
        <span class="name">{t("dj.length")}</span>
        <div class="chips">
          {@render option(t("dj.mash.auto"), choices.seconds === null, () => (mash.choices.seconds = null))}
          {#each LENGTHS as seconds (seconds)}{@render option(clock(seconds), choices.seconds === seconds, () => (mash.choices.seconds = seconds))}{/each}
        </div>
      </div>
      <div class="line">
        <span class="name">{t("editor.speed")}</span>
        <div class="chips">
          {@render option(t("dj.mash.auto"), choices.tempo === null, () => (mash.choices.tempo = null))}
          {#each PACES as pace (pace)}{@render option(t(`dj.pace.${pace}` as Key), choices.tempo === pace, () => (mash.choices.tempo = pace))}{/each}
        </div>
      </div>
      <div class="line">
        <span class="name">{t("dj.mash.drops")}</span>
        <div class="chips">
          {@render option(t("dj.mash.auto"), choices.drops === null, () => (mash.choices.drops = null))}
          {#each [0, 1, 2, 3] as count (count)}{@render option(count ? number(count) : t("dj.mash.noDrops"), choices.drops === count, () => (mash.choices.drops = count))}{/each}
        </div>
      </div>
      {#if choices.drops !== 0}
        <div class="line full">
          <span class="name">{t("dj.mash.dropKind")}</span>
          <div class="chips">
            {@render option(t("dj.mash.auto"), choices.dropKind === null, () => (mash.choices.dropKind = null))}
            {#each DROPS as kind (kind)}{@render option(t(`dj.dropKind.${kind}` as Key), choices.dropKind === kind, () => (mash.choices.dropKind = kind), DROP_ICONS[kind])}{/each}
          </div>
        </div>
      {/if}
      {@render slide("energy", t("dj.mash.energy"), t("dj.mash.calm"), t("dj.mash.intense"))}
      {@render slide("effects", t("dj.effects"), t("dj.mash.few"), t("dj.mash.many"))}
      {@render slide("chaos", t("dj.mash.chaos"), t("dj.mash.safe"), t("dj.mash.wild"))}
    </div>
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
  .options {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px 26px;
    padding: 6px 6px 2px;
    animation: rise 0.22s var(--ease);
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
    .options {
      grid-template-columns: minmax(0, 1fr);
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
