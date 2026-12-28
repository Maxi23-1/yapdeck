<script lang="ts">
  // What was made: who sings and plays when, and what can be done with it.
  import Icon from "../components/Icon.svelte";
  import { call, pickSavePath } from "../lib/bridge";
  import { clock, number, t, type Key } from "../lib/i18n.svelte";
  import { app, attempt, toast } from "../lib/state.svelte";
  import type { Mashup, MashupNote, MashupTurn, Side } from "./api";
  import { COLORS, added, decks } from "./decks.svelte";
  import { painted } from "./frames";
  import { make, mash, pause, play, restart, stopMaking } from "./maker.svelte";
  import { news } from "./news.svelte";
  import type { DjSong } from "./api";
  import { leftOver } from "./time";
  import { namesOf, silly } from "./wish";

  let { mashup }: { mashup: Mashup } = $props();

  const songs = $derived(mashup.songs.map((id) => decks.byId.get(id)));
  const name = $derived(songs.every(Boolean) ? silly(songs as DjSong[]) : t("dj.mashup"));
  const desk = $derived(decks.state.mashup);
  const at = $derived(desk?.at ?? 0);
  const making = $derived(news.state.making);
  const verdict = $derived<Key>(mashup.verdict > 0.7 ? "dj.mash.great" : mashup.verdict > 0.45 ? "dj.mash.good" : "dj.mash.odd");

  /** What matters most comes first. */
  const SAID = ["noParts", "leftOut", "leadSilent", "beatUnfit", "oneVoice", "tempoBent", "unsureBeat", "shortSong", "oneCarries", "tempoChanges", "farTempo", "keysClash", "keysFit", "keysTuned", "tempoClose", "tempoDouble", "bothSing", "tempoFar", "nobodySings"] as const satisfies MashupNote[];
  const notes = $derived(SAID.filter((note) => mashup.notes.includes(note)).slice(0, 2));
  const rows = $derived([
    { name: t("dj.stem.voice"), who: "voice" },
    { name: t("dj.stem.rest"), who: "music" },
    { name: t("dj.stem.bass"), who: "bass" },
    { name: t("dj.stem.drums"), who: "drums" },
  ] as const);
  /** One bar for as long as nobody else takes over. */
  function runs(turns: MashupTurn[], who: "voice" | "music" | "bass" | "drums") {
    const runs: { song: number | null; long: number }[] = [];
    for (const turn of turns) {
      const last = runs.at(-1);
      const long = turn.to - turn.from;
      if (last && last.song === turn[who]) last.long += long;
      else runs.push({ song: turn[who], long });
    }
    return runs;
  }

  const toggle = () => (desk ? pause(desk.playing) : play(0));
  let busy = $state(false);
  async function once<T>(work: Promise<T>): Promise<T | undefined> {
    busy = true;
    const result = await attempt(work);
    busy = false;
    return result;
  }
  const kept = () => (mash.saved = mashup.id);

  async function edit() {
    call("dj_stop_mashup").catch(() => {});
    if ((await once(call("dj_edit_mashup", { names: namesOf(name) }).then(() => true))) !== true) return;
    kept();
    app.page = "editor";
  }

  async function save() {
    const path = await pickSavePath(`${name.replace(/[\\/:*?"<>|]/g, "-")}.mp3`, "mp3");
    if (!path || !(await once(call("dj_export_mashup", { path }).then(() => true)))) return;
    kept();
    toast(t("dj.saved"));
  }

  async function keep() {
    const song = await once(call("dj_keep_mashup", { title: name }));
    if (!song) return;
    kept();
    added([song]);
    toast(t("dj.mash.kept"));
  }

  async function draft() {
    const draft = await once(call("dj_draft_mashup", { title: name }));
    if (!draft) return;
    kept();
    app.sheet = { type: "draft", draft };
  }

  // Going somewhere in the picture. The needle follows the hand, and the music when it is let go.

  let sought = $state<number | null>(null);
  function seek(event: PointerEvent) {
    if (event.button !== 0) return;
    const node = event.currentTarget as HTMLElement;
    const box = node.getBoundingClientRect();
    node.setPointerCapture(event.pointerId);
    const to = (event: PointerEvent) => (sought = Math.min(1, Math.max(0, (event.clientX - box.left) / box.width)) * mashup.duration);
    to(event);
    node.onpointermove = to;
    node.onpointerup = node.onpointercancel = async () => {
      node.onpointermove = node.onpointerup = node.onpointercancel = null;
      if (sought !== null) await play(sought);
      setTimeout(() => (sought = null), 60);
    };
  }
  function step(event: KeyboardEvent) {
    const by = { ArrowRight: 5, ArrowUp: 5, ArrowLeft: -5, ArrowDown: -5 }[event.key];
    if (!by) return;
    event.preventDefault();
    play(Math.min(mashup.duration - 1, Math.max(0, at + by)));
  }
  const needle = (node: HTMLElement) =>
    painted((time) => {
      node.style.left = `${Math.min(1, Math.max(0, (sought ?? decks.tune.now(time)) / mashup.duration)) * 100}%`;
      return sought !== null || decks.tune.busy(time);
    });
</script>

<div class="result">
  <header>
    <button class="play" aria-label={desk?.playing ? t("action.pause") : t("dj.play")} onclick={toggle}><Icon name={desk?.playing ? "pause" : "play"} size={30} /></button>
    <div class="grow">
      <h1 class="clip" dir="auto">{name}</h1>
      <p class="dim num">{desk ? `${clock(sought ?? at)} / ` : ""}{clock(mashup.duration)}  ·  {number(mashup.bpm)} BPM  ·  {[t(verdict), ...notes.map((note) => t(`dj.mash.note.${note}`))].join("  ·  ")}</p>
    </div>
    {#if making}
      <div class="next">
        <span class="small-text num">{leftOver(news.left)}</span>
        <div role="progressbar" aria-label={t("dj.mash.again")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(news.done * 100)}><i style:width="{news.done * 100}%"></i></div>
      </div>
      <button class="btn icon" aria-label={t("action.cancel")} title={t("action.cancel")} onclick={stopMaking}><Icon name="close" /></button>
    {:else}
      <button class="btn" onclick={() => make()}><Icon name="shuffle" />{t("dj.mash.again")}</button>
      <button class="btn" onclick={() => (mash.changing = true)}><Icon name="sliders" />{t("dj.mash.change")}</button>
    {/if}
  </header>

  <!-- Who is heard when. -->
  <div class="plan" dir="ltr">
    <div class="names small-text dim"><span></span>{#each rows as row (row.name)}<span>{row.name}</span>{/each}</div>
    <div
      class="parts"
      role="slider"
      tabindex="0"
      aria-label={t("action.seek")}
      aria-valuemin={0}
      aria-valuemax={Math.round(mashup.duration)}
      aria-valuenow={Math.round(at)}
      aria-valuetext={clock(at)}
      onpointerdown={seek}
      onkeydown={step}
    >
      {#each mashup.parts as part (part.from)}
        <div class={["part", { now: desk && at >= part.from && at < part.to }]} style:flex-grow={part.to - part.from}>
          <span><small>{t(`dj.mash.part.${part.kind}` as Key)}</small></span>
          {#each rows as row (row.name)}
            <i>{#each runs(part.turns, row.who) as run, at (at)}<b style:flex-grow={run.long} style:background={run.song === null ? undefined : COLORS[run.song as Side]}></b>{/each}</i>
          {/each}
        </div>
      {/each}
      {#if desk || sought !== null}<em {@attach needle}></em>{/if}
    </div>
  </div>

  <footer>
    <button class="btn small main" disabled={busy} onclick={save}><Icon name="download" size={16} />{t("dj.saveFile")}</button>
    <button class="btn small" disabled={busy} onclick={draft}><Icon name="plus" size={16} />{t("dj.toSounds")}</button>
    <button class="btn small" disabled={busy} onclick={keep}><Icon name="list" size={16} />{t("dj.mash.keep")}</button>
    <button class="btn small" disabled={busy} onclick={edit}><Icon name="tracks" size={16} />{t("dj.toEditor")}</button>
    <span class="grow"></span>
    <button class="btn small bare" onclick={restart}><Icon name="reset" size={16} />{t("dj.mash.restart")}</button>
  </footer>
</div>

<style>
  .result {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 16px 18px;
    border-radius: 24px;
    background: var(--pane);
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  header p {
    margin-top: 3px;
  }
  .play {
    display: grid;
    place-items: center;
    flex: none;
    width: 66px;
    height: 66px;
    margin-inline-end: 6px;
    border-radius: 22px;
    background: var(--accent);
    color: var(--ink);
    transition: transform 0.12s var(--ease);
  }
  .play:hover {
    transform: scale(1.04);
  }
  .play:active {
    transform: scale(0.94);
  }
  .next {
    display: grid;
    gap: 6px;
    width: 190px;
    font-weight: 600;
  }
  .next div {
    height: 8px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .next i {
    display: block;
    height: 100%;
    border-radius: 9px;
    background: var(--accent);
    transition: width 0.6s linear;
  }
  .plan {
    display: flex;
    gap: 12px;
  }
  .names,
  .part {
    display: grid;
    grid-template-rows: 18px repeat(4, clamp(16px, 2.6vh, 34px));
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
    border-radius: 8px;
    cursor: pointer;
    touch-action: none;
  }
  .part {
    flex: 1 1 0;
    min-width: 0;
  }
  /* A name that is too long wraps out of sight: no name is better than half of one. */
  .part span {
    height: 18px;
    color: var(--dim);
    line-height: 18px;
    overflow: hidden;
  }
  .part span::before {
    content: "";
    display: inline-block;
  }
  .part small {
    display: inline-block;
    font-size: 12px;
    font-weight: 620;
    white-space: nowrap;
  }
  .now span {
    color: var(--text);
  }
  .part i {
    display: flex;
    gap: 2px;
    border-radius: 7px;
    background: var(--raised);
    overflow: hidden;
  }
  .part b {
    flex: 1 1 0;
    opacity: 0.82;
    transition: opacity 0.2s;
  }
  .now b {
    opacity: 1;
  }
  em {
    position: absolute;
    inset: 16px auto -2px;
    width: 3px;
    margin-left: -1px;
    border-radius: 3px;
    background: var(--text);
    box-shadow: 0 0 0 2px var(--pane);
    pointer-events: none;
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }
  @media (max-width: 900px) {
    header {
      flex-wrap: wrap;
    }
    header .grow {
      flex-basis: calc(100% - 100px);
    }
    .play {
      width: 54px;
      height: 54px;
      border-radius: 18px;
    }
  }
</style>
