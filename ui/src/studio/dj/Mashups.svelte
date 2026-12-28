<script lang="ts">
  // Two to four songs of the project become a new one, which comes back as tracks.
  import { onMount } from "svelte";
  import { PRESETS, type DjSong } from "../../dj/api";
  import MashupOptions from "../../dj/MashupOptions.svelte";
  import { news } from "../../dj/news.svelte";
  import { CHARACTERS } from "../../dj/presets";
  import { installStems } from "../../dj/split.svelte";
  import { leftOver, percent, takes } from "../../dj/time";
  import { call } from "../../lib/bridge";
  import { clock, t, type Key } from "../../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../../lib/menu.svelte";
  import { PALETTE } from "../../lib/palette";
  import { app } from "../../lib/state.svelte";
  import Icon from "../../components/Icon.svelte";
  import Yapper from "../../components/Yapper.svelte";
  import { studio } from "../studio.svelte";
  import { LEAST, mash } from "./mash.svelte";
  import Stems from "./Stems.svelte";

  const COLORS = [PALETTE[1], PALETTE[7], PALETTE[4], PALETTE[9]];
  const MOST_OFFERED = 40;
  let more = $state(false);
  let djSongs = $state.raw<DjSong[]>([]);

  onMount(() => {
    mash.watch();
    call("dj_crate").then((crate) => (djSongs = crate.songs)).catch(() => {});
  });
  $effect(() => {
    void [mash.picked, mash.preset, mash.choices.seconds];
    mash.measure();
  });

  const colorOf = (id: string | undefined) => COLORS[mash.picked.findIndex((pick) => (pick.media ?? pick.song) === id)];
  const taken = $derived(news.state.making !== null);
  const offers = (): MenuItem[] => [
    ...app.sounds.filter((sound) => sound.duration >= LEAST).slice(0, MOST_OFFERED).map((sound) => ({ label: sound.title, icon: "note" as const, note: clock(sound.duration), run: () => mash.addSound(sound.id) })),
    ...djSongs.slice(0, MOST_OFFERED).map((song, at) => ({ label: song.title, icon: "dj" as const, note: clock(song.duration), divided: at === 0, run: () => mash.addSong(song) })),
  ];

  async function getSplitter() {
    await installStems();
    if (await call("dj_stems_ready").catch(() => false)) mash.make(true);
  }
</script>

{#if mash.making}
  <div class="making">
    <h3 class="num" role="timer">{leftOver(mash.left)}</h3>
    <div class="bar" role="progressbar" aria-label={t(`dj.mash.step.${mash.making.step}` as Key)} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(mash.progress * 100)}><i style:width={percent(mash.progress)}></i></div>
    <p aria-live="polite">{t(`dj.mash.step.${mash.making.step}` as Key)}</p>
    <p class="dim small-text">{t("studio.dj.goOn")}</p>
    <button class="btn" onclick={() => mash.stop()}><Icon name="close" size={16} />{t("action.cancel")}</button>
  </div>
{:else if mash.made}
  {const { color, look } = $derived(CHARACTERS[mash.made.wish.preset])}
  <div class="made" style:--color={color}>
    <span class="who"><Yapper {look} color="#ffffff" open={0.7} lively /></span>
    <h3>{t("dj.mash.ready")}</h3>
    <p>{clock(mash.made.duration)}  ·  {t(mash.made.verdict > 0.7 ? "dj.mash.great" : mash.made.verdict > 0.45 ? "dj.mash.good" : "dj.mash.odd")}</p>
  </div>
  <button class="go" disabled={!!studio.busy} onclick={() => mash.take(false)}><Icon name="plus" size={20} />{t("studio.dj.addHere")}</button>
  <button class="btn" disabled={!!studio.busy} onclick={() => mash.take(true)}><Icon name="wave" />{t("studio.dj.asNew")}</button>
  <p class="about">{t("studio.dj.addAbout")}</p>
  <button class="btn bare" disabled={!!studio.busy} onclick={() => mash.forget()}><Icon name="trash" />{t("studio.dj.throwAway")}</button>
{:else if mash.asking}
  <Stems about={t("dj.mash.noSplit")} other={t("dj.mash.without")} onget={getSplitter} onother={() => mash.make(false)} />
{:else}
  <p class="about">{t("studio.dj.mashupAbout")}</p>
  <div class="songs">
    {#each mash.all as pick (pick.media ?? pick.song)}
      {const on = $derived(mash.has(pick))}
      <button aria-pressed={on} style:--color={colorOf(pick.media ?? pick.song)} onclick={() => mash.toggle(pick)}><Icon name={on ? "check" : "plus"} size={17} /><span class="grow clip" dir="auto">{pick.title}</span><small class="num">{clock(pick.duration)}</small></button>
    {/each}
    <button class="add" onclick={(event) => openMenu(event, offers)} disabled={!offers().length}><Icon name="queueAdd" size={18} />{t("studio.dj.addSong")}</button>
  </div>

  <h4>{t("dj.mash.presets")}</h4>
  <div class="cards" role="radiogroup" aria-label={t("dj.mash.presets")}>
    {#each PRESETS as preset (preset)}
      {const { color, look } = CHARACTERS[preset]}
      <button role="radio" aria-checked={mash.preset === preset} style:--color={color} title={t(`dj.presetNote.${preset}` as Key)} onclick={() => (mash.preset = preset)}>
        <span class="who"><Yapper {look} {color} open={mash.preset === preset ? 0.7 : 0} /></span><b>{t(`dj.preset.${preset}` as Key)}</b>
      </button>
    {/each}
  </div>
  <p class="about">{t(`dj.presetNote.${mash.preset}` as Key)}</p>

  <button class="btn bare more" aria-expanded={more} onclick={() => (more = !more)}><span class={{ turned: more }}><Icon name="chevron" /></span>{t("dj.mash.more")}</button>
  {#if more}<MashupOptions songs={mash.picked.map(({ title }, place) => ({ title, color: COLORS[place] }))} bind:choices={mash.choices} />{/if}

  <div class="end">
    <button class="go" disabled={mash.picked.length < 2 || taken} onclick={() => mash.make()}><Icon name="wand" size={20} />{t("dj.mash.make")}</button>
    <p aria-live="polite">{taken ? t("dj.mash.isMaking") : mash.picked.length < 2 ? t("dj.mash.needTwo") : mash.guess !== null ? takes(mash.guess) : ""}</p>
  </div>
{/if}

<style>
  .songs {
    display: grid;
    gap: 4px;
  }
  .songs button {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    height: 42px;
    padding: 0 12px;
    border-radius: 13px;
    background: var(--raised);
    font-size: 14px;
    font-weight: 620;
    transition: background 0.14s, color 0.14s;
  }
  .songs button:hover {
    background: var(--hover);
  }
  .songs [aria-pressed="true"],
  .songs [aria-pressed="true"]:hover {
    background: var(--color);
    color: var(--ink);
  }
  .songs small {
    font-size: 13px;
    font-weight: 560;
  }
  .songs .add {
    background: none;
    color: var(--dim);
  }
  .songs .add:hover {
    background: var(--raised);
    color: var(--text);
  }
  .songs .add:disabled {
    display: none;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 5px;
  }
  .cards button {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 54px;
    padding: 0 10px 0 7px;
    border-radius: 15px;
    background: var(--raised);
    font-size: 13.5px;
    line-height: 1.15;
    transition: background 0.16s, color 0.16s, transform 0.14s var(--ease);
  }
  .cards button:hover {
    background: color-mix(in srgb, var(--color) 24%, var(--raised));
  }
  .cards button:active {
    transform: scale(0.97);
  }
  .cards b {
    min-width: 0;
    font-weight: 660;
    overflow-wrap: anywhere;
  }
  .cards [aria-checked="true"],
  .cards [aria-checked="true"]:hover {
    background: var(--color);
    color: var(--ink);
  }
  .who {
    flex: none;
    width: 40px;
    height: 40px;
  }
  .more {
    align-self: flex-start;
    margin-inline-start: -8px;
    padding: 0 10px 0 6px;
  }
  .more span {
    transition: transform 0.2s var(--ease);
  }
  .more .turned {
    transform: rotate(180deg);
  }
  /* Always in reach, however many options are open. */
  .end {
    position: sticky;
    bottom: -18px;
    display: grid;
    flex: none;
    margin: auto -14px -18px;
    padding: 10px 14px 12px;
    background: var(--pane);
  }
  .end p {
    min-height: 26px;
    padding-top: 8px;
    color: var(--dim);
    font-size: 13px;
    font-weight: 560;
    line-height: 18px;
    text-align: center;
  }
  .making {
    display: grid;
    justify-items: center;
    gap: 14px;
    margin: auto 0;
    padding-bottom: 40px;
    text-align: center;
  }
  .making p {
    font-size: 14px;
  }
  h3 {
    font-size: 20px;
    font-weight: 720;
    letter-spacing: -0.015em;
  }
  .bar {
    width: 100%;
    height: 14px;
    border-radius: 8px;
    background: var(--raised);
    overflow: hidden;
  }
  .bar i {
    display: block;
    min-width: 14px;
    height: 100%;
    border-radius: 8px;
    background: #f59fe2;
    transition: width 0.6s linear;
  }
  .made {
    display: grid;
    justify-items: center;
    gap: 3px;
    padding: 18px 14px 16px;
    border-radius: 20px;
    background: var(--color);
    color: var(--ink);
    text-align: center;
    animation: rise 0.3s var(--ease);
  }
  .made .who {
    width: 84px;
    height: 84px;
    margin-bottom: 6px;
  }
  .made p {
    font-size: 14px;
    font-weight: 560;
  }
</style>
