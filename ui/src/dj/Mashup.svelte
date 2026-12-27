<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Slider from "../components/Slider.svelte";
  import Yapper from "../components/Yapper.svelte";
  import type { Look } from "../lib/api";
  import { call, pickSavePath } from "../lib/bridge";
  import { clock, number, t, type Key } from "../lib/i18n.svelte";
  import { app, attempt, pauseSound, stopSound, toast } from "../lib/state.svelte";
  import { PARTS, type Mashup, type MashupNames, type MashupNote, type Side } from "./api";
  import { COLORS, SIDES, added, decks } from "./decks.svelte";
  import { MASHUP, make, mash, play, silly, swap } from "./maker.svelte";
  import { installStems, stems } from "./split.svelte";

  const songs = $derived(mash.songs.map((id) => (id ? decks.byId.get(id) : undefined)));
  const made = $derived(mash.made);
  /** The songs of what is on screen, which may not be those that are chosen now. */
  const pair = $derived(made?.songs.map((id) => decks.byId.get(id)) ?? []);
  const name = $derived(made ? (pair[0] && pair[1] ? silly(pair[0], pair[1]) : t("dj.mashup")) : "");
  const current = $derived(!!made && made.songs.every((id, side) => id === mash.songs[side]));
  const playing = $derived(app.playing.find((item) => item.sound === MASHUP));
  const at = $derived(playing?.position ?? 0);
  const LOOKS: Look[] = [{ body: "round", eyes: "big", mouth: "open", top: "ears" }, { body: "bean", eyes: "star", mouth: "smile", top: "antenna" }];
  const STEPS = ["listen", "split", "plan", "render"];
  const done = $derived(mash.working ? (STEPS.indexOf(mash.working.step) + mash.working.progress) / STEPS.length : 0);
  const verdict = (made: Mashup): Key => (made.verdict > 0.7 ? "dj.mash.great" : made.verdict > 0.45 ? "dj.mash.good" : "dj.mash.odd");

  const KINDS = ["intro", "tease", "verse", "build", "drop", "break", "final", "outro"] as const;
  /** Others only matter to whoever makes it. */
  const SAID = ["noParts", "unsureBeat", "farTempo", "keysClash", "keysFit", "keysTuned", "tempoClose", "tempoDouble", "bothSing"] as const satisfies MashupNote[];
  const notes = $derived(made ? SAID.filter((note) => made.notes.includes(note)).slice(0, 3) : []);
  const names = (): MashupNames => ({
    title: name,
    parts: [...PARTS.map((part) => t(`dj.stem.${part}`)), t("dj.wholeSong"), t("dj.effects")],
    kinds: Object.fromEntries(KINDS.map((kind) => [kind, t(`dj.mash.part.${kind}`)])),
  });

  const toggle = () => (playing ? pauseSound(MASHUP, !playing.paused) : play(0));

  async function edit() {
    stopSound(MASHUP);
    if ((await attempt(call("dj_edit_mashup", { names: names() }).then(() => true))) === true) app.page = "editor";
  }

  async function save() {
    const path = await pickSavePath(`${name.replace(/[\\/:*?"<>|]/g, "-")}.mp3`, "mp3");
    if (path && (await attempt(call("dj_export_mashup", { path }).then(() => true)))) toast(t("dj.saved"));
  }

  async function keep() {
    const song = await attempt(call("dj_keep_mashup", { title: name }));
    if (!song) return;
    added([song]);
    toast(t("dj.mash.kept"));
  }

  async function draft() {
    const draft = await attempt(call("dj_draft_mashup", { title: name }));
    if (draft) app.sheet = { type: "draft", draft };
  }

  async function getSplitter() {
    await installStems();
    if (await call("dj_stems_ready").catch(() => false)) make({}, true);
  }

  function seek(event: PointerEvent) {
    if (!made) return;
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    play(((event.clientX - box.left) / box.width) * made.duration);
  }
</script>

<section class="mash">
  <div class="pair">
    {#each SIDES as side (side)}
      {const song = $derived(songs[side])}
      <div class={["slot", { filled: song, over: decks.dragged?.over === side }]} data-deck={side} style:--color={COLORS[side]}>
        {#if song}
          <span class="face"><Yapper look={LOOKS[side]} color={COLORS[side]} open={playing && !playing.paused && made?.parts.find((part) => at >= part.from && at < part.to)?.voice === side ? 0.4 + 0.4 * Math.sin(at * 9) : 0} /></span>
          <div class="grow">
            <strong class="clip" dir="auto">{song.title}</strong>
            <span class="clip" dir="auto">{[song.artist, song.bpm ? `${number(song.bpm)} BPM` : null].filter(Boolean).join("  ·  ")}</span>
          </div>
          <button aria-label={t("dj.mash.other")} title={t("dj.mash.other")} onclick={() => (mash.songs[side] = null)}><Icon name="close" /></button>
        {:else}
          <p>{t("dj.mash.pick")}</p>
        {/if}
      </div>
      {#if !side}<b class="plus"><Icon name="plus" size={26} /></b>{/if}
    {/each}
  </div>

  {#if mash.working}
    <div class="stage working">
      <h2>{t(`dj.mash.step.${mash.working.step}` as Key)}</h2>
      <div class="progress" role="progressbar" aria-valuenow={Math.round(done * 100)}><i style:width="{done * 100}%"></i></div>
      <button class="btn small bare" onclick={() => call("dj_cancel_mashup").catch(() => {})}>{t("action.cancel")}</button>
    </div>
  {:else if mash.asking}
    <div class="stage working">
      <p>{t("dj.mash.noSplit")}</p>
      <div class="row">
        <button class="btn main" disabled={stems.progress !== null} onclick={getSplitter}><Icon name="download" />{stems.progress === null ? t("dj.mash.getSplit") : `${number(stems.progress * 100)}%`}</button>
        <button class="btn" disabled={stems.progress !== null} onclick={() => make({}, false)}>{t("dj.mash.without")}</button>
      </div>
    </div>
  {:else if made && current}
    <div class="stage">
      <div class="result">
        <button class="play" aria-label={playing && !playing.paused ? t("action.pause") : t("dj.play")} onclick={toggle}><Icon name={playing && !playing.paused ? "pause" : "play"} size={30} /></button>
        <div class="grow">
          <h1 class="clip" dir="auto">{name}</h1>
          <p class="dim num">{t(verdict(made))}  ·  {number(made.bpm)} BPM  ·  {clock(playing ? at : made.duration)}</p>
          {#if notes.length}<p class="dim small-text">{notes.map((note) => t(`dj.mash.note.${note}`)).join("  ·  ")}</p>{/if}
        </div>
        <button class="btn" onclick={() => make()}><Icon name="shuffle" />{t("dj.mash.again")}</button>
        <button class="btn" onclick={swap}><Icon name="mic" />{t("dj.mash.swap")}</button>
      </div>
      <!-- Who is heard when. -->
      <div class="plan" dir="ltr">
        <div class="names small-text dim"><span></span><span>{t("dj.mash.voice")}</span><span>{t("dj.mash.music")}</span></div>
        <div class="parts" role="presentation" onpointerdown={seek}>
          {#each made.parts as part (part.from)}
            <div class="part" style:flex-grow={part.to - part.from}>
              <span class="clip">{t(`dj.mash.part.${part.kind}` as Key)}</span>
              {#each [part.voice, part.music] as who, row (row)}<i class={{ quiet: who === null }} style:background={who === null ? undefined : COLORS[who as Side]}></i>{/each}
            </div>
          {/each}
          {#if playing}<b style:left="{(at / made.duration) * 100}%"></b>{/if}
        </div>
      </div>
      <div class="ways">
        <button class="btn small" onclick={save}><Icon name="download" size={16} />{t("dj.saveFile")}</button>
        <button class="btn small" onclick={draft}><Icon name="plus" size={16} />{t("dj.toSounds")}</button>
        <button class="btn small" onclick={keep}><Icon name="list" size={16} />{t("dj.mash.keep")}</button>
        <button class="btn small" onclick={edit}><Icon name="scissors" size={16} />{t("dj.mash.edit")}</button>
      </div>
    </div>
  {:else}
    <div class="stage start">
      <button class="go" disabled={!songs[0] || !songs[1]} onclick={() => make()}>{t("dj.mash.make")}</button>
      <div class="chaos">
        <span>{t("dj.mash.safe")}</span>
        <Slider value={mash.chaos} reset={0.5} label={t("dj.mash.chaos")} oninput={(value) => (mash.chaos = value)} />
        <span>{t("dj.mash.wild")}</span>
      </div>
    </div>
  {/if}
</section>

<style>
  .mash {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: none;
  }
  .pair {
    position: relative;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  .slot {
    display: flex;
    align-items: center;
    gap: 16px;
    height: 108px;
    min-width: 0;
    padding: 0 40px 0 18px;
    border-radius: 24px 8px 8px 24px;
    background: var(--pane);
    color: var(--dim);
  }
  .slot:last-child {
    padding: 0 18px 0 40px;
    border-radius: 8px 24px 24px 8px;
  }
  .slot p {
    flex: 1;
    text-align: center;
    font-weight: 560;
  }
  .filled {
    background: var(--color);
    color: var(--ink);
  }
  .over {
    box-shadow: inset 0 0 0 4px var(--color);
  }
  .filled.over {
    box-shadow: inset 0 0 0 4px #fff;
  }
  .slot strong,
  .slot .grow span {
    display: block;
  }
  .slot strong {
    font-size: 22px;
    font-weight: 740;
    letter-spacing: -0.02em;
    line-height: 28px;
  }
  .slot .grow span {
    font-weight: 560;
  }
  .face {
    flex: none;
    width: 76px;
    height: 76px;
  }
  .slot button {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 11px;
  }
  .slot button:hover {
    background: rgb(0 0 0 / 0.12);
  }
  .plus {
    position: absolute;
    inset: 50% auto auto 50%;
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    border-radius: 50%;
    background: var(--solid);
    color: var(--on-solid);
    box-shadow: 0 0 0 6px var(--bg);
    transform: translate(-50%, -50%);
  }
  .stage {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 14px;
    min-height: 218px;
    padding: 18px 20px;
    border-radius: 24px;
    background: var(--pane);
  }
  .start,
  .working {
    align-items: center;
    text-align: center;
  }
  .working p {
    max-width: 480px;
  }
  .go {
    min-width: 340px;
    height: 88px;
    padding: 0 38px;
    border-radius: 28px;
    background: var(--accent);
    color: var(--ink);
    font-size: 30px;
    font-weight: 780;
    letter-spacing: -0.02em;
    text-align: center;
    transition: transform 0.14s var(--ease);
  }
  .go:hover {
    transform: scale(1.025);
  }
  .go:active {
    transform: scale(0.97);
  }
  .go:disabled {
    opacity: 0.35;
    pointer-events: none;
  }
  .chaos {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 320px;
    color: var(--dim);
    font-weight: 560;
  }
  .progress {
    width: min(460px, 100%);
    height: 12px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .progress i {
    display: block;
    height: 100%;
    border-radius: 9px;
    background: var(--accent);
    transition: width 0.4s;
  }
  .result {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .play {
    display: grid;
    place-items: center;
    flex: none;
    width: 68px;
    height: 68px;
    border-radius: 22px;
    background: var(--accent);
    color: var(--ink);
    transition: transform 0.12s var(--ease);
  }
  .play:active {
    transform: scale(0.94);
  }
  .plan {
    display: flex;
    gap: 12px;
  }
  .names,
  .part {
    display: grid;
    grid-template-rows: 18px 24px 24px;
    gap: 3px;
  }
  .names span {
    align-self: center;
  }
  .parts {
    position: relative;
    display: flex;
    flex: 1;
    gap: 3px;
    min-width: 0;
    cursor: pointer;
  }
  .part {
    flex: 1 1 0;
    min-width: 0;
  }
  .part span {
    font-size: 12px;
    font-weight: 620;
    color: var(--dim);
  }
  .part i {
    border-radius: 7px;
  }
  .part .quiet {
    background: var(--raised);
  }
  .parts b {
    position: absolute;
    inset: 18px auto 0;
    width: 3px;
    margin-left: -1px;
    border-radius: 3px;
    background: var(--text);
    box-shadow: 0 0 0 2px var(--pane);
    pointer-events: none;
  }
  .ways {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }
</style>
