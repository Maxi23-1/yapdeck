<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";
  import Tour from "../components/Tour.svelte";
  import { call, pickSavePath } from "../lib/bridge";
  import { clock, number, t } from "../lib/i18n.svelte";
  import { app, attempt, toast } from "../lib/state.svelte";
  import Center from "./Center.svelte";
  import Deck from "./Deck.svelte";
  import { act, decks, watch } from "./decks.svelte";
  import { areKeysShown, listenToKeys, showKeys } from "./keys.svelte";
  import Mashup from "./Mashup.svelte";
  import { pause } from "./maker.svelte";
  import { catchUp, news } from "./news.svelte";
  import Pads from "./Pads.svelte";
  import Songs from "./Songs.svelte";
  import { installStems, stems } from "./split.svelte";
  import Waves from "./Waves.svelte";

  let songs = $state<ReturnType<typeof Songs>>();
  let raised = $state(false);
  let below = $state<"songs" | "pads">("songs");
  /** Seconds of the recording that has just ended. */
  let taped = $state<number | null>(null);
  let saving = $state(false);

  /** One thing after the other: what is newer is explained the next time the page is opened. */
  const known = app.settings.seen.includes("dj");
  const tour = $derived(decks.mashing ? "mashup" : known ? "decks" : "dj");

  onMount(() => {
    const undo = [watch(), listenToKeys()];
    news.show(news.mashing);
    catchUp();
    app.dropper = (event) => {
      if (event.type === "drop") {
        decks.tuck(false);
        below = "songs";
        songs?.take(event.paths);
      }
    };
    return () => {
      app.dropper = null;
      undo.forEach((off) => off());
    };
  });

  const mix = $derived(decks.state);
  const unheard = $derived(app.settings.route === "off" || (app.settings.route === "direct" && !app.mic.attached));

  async function others() {
    if (!mix.toOthers && unheard) {
      app.settingsSection = "audio";
      app.page = "settings";
      return;
    }
    const on = !mix.toOthers;
    await attempt(call("dj_to_others", { on }));
    if (on) toast(t("dj.othersHear"));
  }

  async function record() {
    if (mix.recording === null) return void attempt(call("dj_record"));
    const length = await attempt(call("dj_stop_recording"));
    if (length) taped = length;
  }

  /** Making mashups needs the songs. */
  const tucked = $derived(decks.tucked && !decks.mashing);
  function open(which: typeof below) {
    below = which;
    decks.tuck(false);
  }
  function hide() {
    raised = false;
    decks.tuck(true);
  }

  const name = () => t("dj.mixName", { date: new Date().toLocaleDateString() });

  async function saveFile(extension: "mp3" | "wav") {
    const path = await pickSavePath(`${name().replace(/[\\/:*?"<>|]/g, "-")}.${extension}`, extension);
    if (!path) return;
    saving = true;
    if ((await attempt(call("dj_export", { path }).then(() => true))) === true) {
      toast(t("dj.saved"));
      taped = null;
    }
    saving = false;
  }

  async function keep() {
    saving = true;
    const draft = await attempt(call("dj_draft", { title: name() }));
    saving = false;
    if (!draft) return;
    taped = null;
    app.sheet = { type: "draft", draft };
  }
</script>

<div class={["page", { full: decks.full, raised, tucked, four: mix.count === 4 }]}>
  <div class="top">
    <div class="tabs" role="tablist">
      <button class="chip" role="tab" aria-selected={!decks.full && !decks.mashing} title={t("dj.easyAbout")} onclick={() => decks.setFull(false)}>{t("dj.easy")}</button>
      <button class="chip" role="tab" aria-selected={decks.full && !decks.mashing} title={t("dj.fullAbout")} onclick={() => decks.setFull(true)}>{t("dj.full")}</button>
      <button class="chip" role="tab" aria-selected={decks.mashing} title={t("dj.mashupAbout")} onclick={() => news.show(true)}>{t("dj.mashup")}{#if news.fresh || news.state.making}<i class={["news", { busy: news.state.making }]}></i>{/if}</button>
    </div>
    {#if !decks.mashing}<div class="count" role="radiogroup" aria-label={t("dj.count")} title={t("dj.count")} data-tour="decks.count">
      {#each [2, 4] as const as count (count)}
        <button role="radio" aria-checked={mix.count === count} onclick={() => decks.setCount(count)}><span class="num">{number(count)}</span><Icon name="disc" size={16} /></button>
      {/each}
    </div>{/if}
    <span class="grow"></span>
    {#if !decks.mashing && mix.mashup?.playing}
      <button class="btn small also" onclick={() => pause(true)}><Icon name="pause" size={16} />{t("dj.mashup")}</button>
    {:else if decks.mashing && decks.playing}
      <button class="btn small also" onclick={() => decks.sides.forEach((deck) => act({ do: "pause", deck }))}><Icon name="pause" size={16} />{t("dj.decks")}</button>
    {/if}
    {#if !decks.mashing}<button class="btn small bare" aria-pressed={areKeysShown()} title={t("dj.keysAbout")} onclick={() => showKeys(!areKeysShown())}><Icon name="keyboard" /><span class="words">{t("dj.keys")}</span></button>{/if}
    <button class={["btn small", { rec: mix.recording !== null }]} aria-pressed={mix.recording !== null} title={t("dj.record")} onclick={record}>
      <Icon name={mix.recording === null ? "record" : "stop"} size={16} />{#if mix.recording === null}<span class="record">{t("dj.record")}</span>{:else}{clock(mix.recording)}{/if}
    </button>
    <button class={["btn small", { live: mix.toOthers && !unheard && !mix.muted }]} aria-pressed={mix.toOthers} title={t("dj.othersAbout")} onclick={others}>
      <Icon name="people" size={17} />{mix.toOthers && !unheard && !mix.muted ? t("dj.othersOn") : t("dj.others")}
    </button>
    <label class="master" title={t("dj.master")}>
      <Icon name="speaker" size={18} />
      <span><i style:transform="scaleX({Math.min(1, mix.level)})"></i>
      <input type="range" min="0" max="1.4" step="0.01" value={mix.master} aria-label={t("dj.master")} oninput={(event) => act({ do: "master", value: event.currentTarget.valueAsNumber })} ondblclick={() => act({ do: "master", value: 1 })} /></span>
    </label>
  </div>

  {#if decks.mashing}
    <Mashup />
  {:else}
    <Waves />
    <!-- A stands on the left everywhere, like on every real pair of decks. -->
    <div class="decks" dir="ltr">
      {#each decks.sides as side (side)}<Deck {side} />{/each}
      <Center />
    </div>
  {/if}

  <div class="below" data-tour="dj.songs">
    {#if !decks.mashing}<nav>
      <button class="chip" aria-pressed={!tucked && below === "songs"} onclick={() => open("songs")}>{t("dj.songs")}</button>
      <button class="chip" aria-pressed={!tucked && below === "pads"} onclick={() => open("pads")}>{t("tab.sounds")}</button>
      {#if tucked}<button class="btn icon small bare show" aria-label={t("dj.show")} title={t("dj.show")} onclick={() => open(below)}><Icon name="chevron" /></button>{/if}
    </nav>{/if}
    <div class="library">
      {#if below === "songs" || decks.mashing}<Songs bind:this={songs} bind:raised onhide={decks.mashing ? undefined : hide} />{:else}<Pads onhide={hide} />{/if}
    </div>
  </div>
</div>

{#key tour}<Tour page={tour} />{/key}

{#if stems.asking}
  <Modal title={t("dj.stemsTitle")} width={480} onclose={() => stems.progress === null && (stems.asking = null)}>
    <p>{t("dj.stemsAbout")}</p>
    <p class="dim note">{t("dj.stemsSize")}</p>
    {#if stems.progress !== null}<div class="progress"><i style:width="{stems.progress * 100}%"></i></div>{/if}
    {#snippet footer()}
      <button class="btn bare" disabled={stems.progress !== null} onclick={() => (stems.asking = null)}>{t("action.cancel")}</button>
      <button class="btn main" disabled={stems.progress !== null} onclick={installStems}><Icon name="download" />{stems.progress === null ? t("dj.stemsGet") : `${number(stems.progress * 100)}%`}</button>
    {/snippet}
  </Modal>
{/if}

{#if taped !== null}
  <Modal title={t("dj.taped", { time: clock(taped) })} width={480} onclose={() => !saving && (taped = null)}>
    <p class="dim">{t("dj.tapedAbout")}</p>
    <div class="ways">
      <button class="btn main" disabled={saving} onclick={() => saveFile("mp3")}><Icon name="download" />{t("dj.saveFile")}</button>
      <button class="btn" disabled={saving} onclick={() => saveFile("wav")}>WAV</button>
      <button class="btn" disabled={saving || taped > 1800} onclick={keep}><Icon name="plus" />{t("dj.toSounds")}</button>
    </div>
  </Modal>
{/if}

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 9px;
    min-width: 0;
    min-height: 0;
    padding: 0 12px 12px;
    overflow: hidden auto;
    --waves: clamp(104px, 19vh, 340px);
  }
  .full {
    --waves: clamp(92px, 15vh, 300px);
  }
  .four {
    --waves: clamp(116px, 20.5vh, 420px);
  }
  .four.full {
    --waves: clamp(112px, 18vh, 400px);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 7px;
    flex: none;
  }
  .tabs {
    display: flex;
    gap: 2px;
  }
  .tabs .chip,
  nav .chip {
    height: 32px;
  }
  .news {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--good);
  }
  .busy {
    background: var(--accent);
    animation: beat 0.7s ease-in-out infinite alternate;
  }
  @keyframes beat {
    to {
      opacity: 0.35;
      transform: scale(0.75);
    }
  }
  .count {
    display: flex;
    gap: 2px;
    margin-inline-start: 4px;
    padding: 3px;
    border-radius: 99px;
    background: var(--pane);
  }
  .count button {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 9px 0 11px;
    border-radius: 99px;
    color: var(--dim);
    font-weight: 680;
    transition: background 0.12s, color 0.12s;
  }
  .count button:hover {
    color: var(--text);
  }
  .count [aria-checked="true"] {
    background: var(--hover);
    color: var(--text);
  }
  .also {
    background: var(--accent);
    color: var(--ink);
  }
  .also:hover {
    background: var(--accent);
  }
  .top [aria-pressed="true"].bare {
    background: var(--raised);
    color: var(--text);
  }
  .rec {
    background: #ff7d68;
    color: var(--ink);
  }
  .rec:hover {
    background: #ff7d68;
  }
  .live {
    background: var(--accent);
    color: var(--ink);
  }
  .live:hover {
    background: var(--accent);
  }
  .master {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-inline-start: 6px;
    color: var(--dim);
  }
  .master span {
    position: relative;
    width: 116px;
    height: 22px;
  }
  .master span::before,
  .master i {
    content: "";
    position: absolute;
    inset: 7px 0;
    border-radius: 9px;
    background: var(--hover);
  }
  .master i {
    background: var(--good);
    transform-origin: left;
  }
  .master input {
    position: relative;
    width: 100%;
    height: 22px;
    margin: 0;
    background: none;
    -webkit-appearance: none;
    appearance: none;
  }
  .master input::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 12px;
    height: 20px;
    border-radius: 6px;
    background: var(--solid);
    box-shadow: 0 0 0 3px var(--bg);
  }
  .decks {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(250px, 320px) minmax(0, 1fr);
    gap: 10px;
    flex: none;
  }
  .decks > :global(.center) {
    grid-area: 1 / 2 / span 1 / 3;
  }
  .four .decks > :global(.center) {
    grid-row: 1 / span 2;
  }
  @media (min-width: 1700px) {
    .decks {
      grid-template-columns: minmax(0, 1fr) minmax(360px, 24vw) minmax(0, 1fr);
    }
  }
  @media (max-width: 1060px) {
    .decks {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .decks > :global(.center) {
      grid-area: 2 / 1 / auto / -1;
    }
    .four .decks > :global(.center) {
      grid-area: 3 / 1 / auto / -1;
    }
  }
  @media (max-width: 900px) {
    .words {
      display: none;
    }
    .master span {
      width: 84px;
    }
  }
  @media (max-width: 820px) {
    .record {
      display: none;
    }
  }
  .raised .decks {
    display: none;
  }
  .below {
    display: flex;
    gap: 8px;
    flex: 1;
    min-height: 128px;
  }
  .library {
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
  /* The waves get the room. */
  .tucked > :global(.waves) {
    flex: 1 0 var(--waves);
    min-height: 0;
    height: auto;
  }
  .tucked .library {
    display: none;
  }
  .tucked .below {
    flex: none;
    min-height: 0;
  }
  .tucked nav {
    flex: 1;
    flex-direction: row;
    border-radius: 14px;
    background: var(--pane);
    padding: 4px;
  }
  .tucked nav .chip {
    height: 30px;
    padding: 0 13px;
    writing-mode: initial;
    transform: none;
  }
  .show {
    margin-inline-start: auto;
    transform: rotate(180deg);
  }
  /* The page scrolls then, so the list may as well be of use. */
  @media (max-height: 700px) {
    .below {
      min-height: 230px;
    }
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  nav .chip {
    writing-mode: vertical-rl;
    height: auto;
    padding: 12px 6px;
    transform: rotate(180deg);
  }
  @media (max-height: 800px) {
    nav .chip {
      padding: 7px 5px;
      font-size: 12.5px;
    }
  }
  .note {
    margin-top: 10px;
  }
  .progress {
    height: 8px;
    margin-top: 18px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .progress i {
    display: block;
    height: 100%;
    border-radius: 9px;
    background: var(--accent);
    transition: width 0.3s;
  }
  .ways {
    display: flex;
    gap: 8px;
    margin-top: 18px;
  }
</style>
