<script lang="ts">
  import { onMount } from "svelte";
  import type { EffectConfig, Voice } from "../lib/api";
  import { call, pickFiles, pickSavePath } from "../lib/bridge";
  import { maybe, t, tn } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { PALETTE } from "../lib/palette";
  import { pose } from "../lib/quick";
  import { app, attempt, chooseVoice, toast, toggleHearSelf, toggleVoice, watchLevels } from "../lib/state.svelte";
  import ChainEditor from "../components/ChainEditor.svelte";
  import Grid from "../components/Grid.svelte";
  import Hotkey from "../components/Hotkey.svelte";
  import Icon from "../components/Icon.svelte";
  import QuickStrip from "../components/QuickStrip.svelte";
  import Yapper from "../components/Yapper.svelte";

  let query = $state("");
  let category = $state<string>("all");
  /** The voice being changed. While set, the gallery gives way to its effects. */
  let draft = $state<Voice | null>(null);
  let dirty = $state(false);

  onMount(() => {
    const unwatch = watchLevels();
    return () => {
      unwatch();
      if (dirty) revert();
    };
  });

  const nameOf = (voice: Voice) => (voice.custom ? voice.name : maybe(`voice.${voice.id}`, voice.name));
  const aboutOf = (voice: Voice) => (voice.custom ? voice.about : maybe(`voice.${voice.id}.about`, voice.about));

  const categories = $derived([...new Set(app.voices.filter((v) => !v.custom).map((v) => v.category))]);
  const mine = $derived(app.voices.filter((voice) => voice.custom));
  const favorites = $derived(app.voices.filter((voice) => voice.favorite));
  const shown = $derived(
    app.voices.filter((voice) => {
      const needle = query.trim().toLowerCase();
      if (needle) return `${nameOf(voice)} ${voice.name} ${aboutOf(voice)}`.toLowerCase().includes(needle);
      if (category === "all") return true;
      if (category === "mine") return voice.custom;
      if (category === "favorites") return voice.favorite;
      return voice.category === category && !voice.custom;
    }),
  );

  const current = $derived(draft ?? app.currentVoice ?? app.voices[0]);
  const isOn = $derived(app.voice.on && app.voice.current === current?.id);
  const open = $derived(Math.min(1, (app.voiceChanged ? app.levels.voice : app.levels.mic) * 2.4));

  // Making voices

  const EMPTY: Omit<Voice, "color" | "look"> = {
    id: "",
    name: "",
    category: "Mine",
    about: "",
    chain: [],
    custom: true,
    changed: false,
    favorite: false,
    hotkey: null,
  };
  const PARTS = {
    body: ["blob", "round", "square", "tall", "wide", "spiky", "ghost", "bot", "drop", "cloud", "bean", "hex"],
    eyes: ["dot", "big", "sleepy", "angry", "cyclops", "visor", "wink", "spiral", "star", "cross", "three", "tired"],
    mouth: ["smile", "fangs", "flat", "zigzag", "open", "grill", "tongue", "beak", "small", "teeth"],
    top: ["none", "horns", "antenna", "halo", "headset", "tophat", "crown", "ears", "mohawk", "leaf", "cap", "bolt"],
  };
  const any = <T,>(list: readonly T[]): T => list[Math.floor(Math.random() * list.length)];
  const face = () => ({
    look: { body: any(PARTS.body), eyes: any(PARTS.eyes), mouth: any(PARTS.mouth), top: any(PARTS.top) },
    color: any(PALETTE),
  });

  function create() {
    draft = { ...EMPTY, ...face(), name: t("lab.untitled") };
    dirty = true;
    attempt(call("set_chain", { chain: [] }));
    if (!app.voice.on) attempt(call("set_voice_on", { on: true }));
  }

  async function customise(voice: Voice) {
    if (app.voice.current !== voice.id || !app.voice.on) await chooseVoice(voice.id);
    draft = structuredClone($state.snapshot(voice)) as Voice;
    dirty = false;
  }

  function revert() {
    dirty = false;
    const id = app.voice.current;
    attempt(call("set_voice", { id }));
  }

  function leave() {
    if (dirty) revert();
    draft = null;
  }

  function setChain(chain: EffectConfig[]) {
    draft!.chain = chain;
    dirty = true;
    attempt(call("set_chain", { chain: $state.snapshot(chain) }));
  }

  function setParam(effect: number, param: string, value: number) {
    draft!.chain[effect].params[param] = value;
    dirty = true;
    call("set_param", { effect, param, value }).catch(() => {});
  }

  function setEnabled(effect: number, on: boolean) {
    draft!.chain[effect].enabled = on;
    dirty = true;
    call("set_effect_enabled", { effect, on }).catch(() => {});
  }

  /** What makes a new voice of one that may exist, with a name of its own. */
  function asCopy(voice: Voice): Partial<Voice> {
    const original = app.voices.find((item) => item.id === voice.id);
    const renamed = !original || voice.name !== original.name;
    return { id: "", custom: true, changed: false, hotkey: null, name: renamed ? voice.name : t("lab.copyOf", { name: nameOf(original) }) };
  }

  /** The voice as it sounds now, with the quick controls, or only those if no voice is on. */
  async function keepQuick() {
    const base = draft ?? (app.voice.on ? app.currentVoice : null);
    const voice: Voice = base ? structuredClone($state.snapshot(base) as Voice) : { ...EMPTY, ...face(), name: t("lab.untitled") };
    const saved = await attempt(call("keep_quick", { voice: { ...voice, ...asCopy(voice) } }));
    if (!saved) return;
    dirty = false;
    draft = null;
    toast(t("lab.saved", { name: nameOf(saved) }));
  }

  async function save(asNew: boolean) {
    const voice = $state.snapshot(draft!) as Voice;
    if (asNew) {
      Object.assign(voice, asCopy(voice));
    }
    const saved = await attempt(call("save_voice", { voice }));
    if (!saved) return;
    dirty = false;
    draft = null;
    await chooseVoice(saved.id);
    toast(t("lab.saved", { name: nameOf(saved) }));
  }

  function voiceMenu(voice: Voice): MenuItem[] {
    const patch = (change: { favorite?: boolean }) => {
      app.voices = app.voices.map((item) => (item.id === voice.id ? { ...item, ...change } : item));
      attempt(call("update_voice", { id: voice.id, patch: change }));
    };
    const items: MenuItem[] = [
      { label: t("voice.customise"), icon: "sliders", run: () => customise(voice) },
      {
        label: voice.favorite ? t("sound.unfavorite") : t("sound.favorite"),
        icon: voice.favorite ? "heartFull" : "heart",
        run: () => patch({ favorite: !voice.favorite }),
      },
      {
        label: t("voice.share"),
        icon: "upload",
        run: async () => {
          const path = await pickSavePath(voice.name, "yapvoice");
          if (path) await attempt(call("export_voice", { id: voice.id, path }));
        },
      },
    ];
    if (voice.changed) items.push({ label: t("voice.reset"), icon: "reset", divided: true, run: () => attempt(call("reset_voice", { id: voice.id })) });
    if (voice.custom) items.push({ label: t("action.delete"), icon: "trash", danger: true, divided: true, run: () => attempt(call("delete_voice", { id: voice.id })) });
    return items;
  }

  async function importVoice() {
    const [path] = await pickFiles({ filters: [{ name: "Yapdeck", extensions: ["yapvoice"] }] });
    if (path) await attempt(call("import_voice", { path }));
  }
</script>

<div class="whole">
<QuickStrip onkeep={keepQuick} />
<div class="page">
  {#if current}
    <aside style:background={current.color}>
      <div class="text">
        {#if draft}
          <button class="round" aria-label={t("action.back")} onclick={leave}><Icon name="back" size={20} /></button>
          <input class="rename" dir="auto" aria-label={t("lab.name")} bind:value={draft.name} oninput={() => (dirty = true)} />
          <div class="row">
            <button class="ink small" onclick={() => (Object.assign(draft!, face()), (dirty = true))}><Icon name="shuffle" size={16} />{t("lab.face")}</button>
          </div>
        {:else}
          <h1 dir="auto">{nameOf(current)}</h1>
          <p dir="auto">{aboutOf(current)}</p>
        {/if}
      </div>
      <div class="creature" style:--pose={pose(app.quick)}><Yapper look={current.look} color={current.color} {open} lively /></div>
      <div class="controls">
        {#if app.voice.on && app.voice.hearSelf}
          <p class="hint">{t("voice.useHeadphones")}</p>
        {/if}
        <div class="row">
          {#if draft}
            <button class="ink grow" disabled={!dirty} onclick={() => save(false)}>{t("action.save")}</button>
          {:else}
            <button class={["ink grow", { soft: isOn }]} onclick={() => (isOn ? toggleVoice(false) : chooseVoice(current.id))}>
              <Icon name={isOn ? "stop" : "mic"} />{isOn ? t("voice.turnOff") : t("voice.use")}
            </button>
          {/if}
          <button data-tour="voices.hear" class={["ink square", { soft: !app.voice.hearSelf }]} aria-pressed={app.voice.hearSelf} aria-label={t("voice.hearSelf")} title={t("voice.hearSelf")} onclick={() => toggleHearSelf()}><Icon name="ear" size={20} /></button>
        </div>
        {#if draft}
          <!-- One that was never saved has nothing to be a copy of. -->
          {#if draft.id}<button class="ink soft" onclick={() => save(true)}>{t("lab.saveNew")}</button>{/if}
        {:else}
          <div class="row key-row">
            <div class="grow"><Hotkey
              value={current.hotkey}
              label={t("voice.hotkey")}
              owner={current.id}
              onchange={(hotkey) => {
                app.voices = app.voices.map((item) => (item.id === current.id ? { ...item, hotkey } : item));
                attempt(call("update_voice", { id: current.id, patch: { hotkey } }));
              }}
            /></div>
            <button data-tour="voices.tune" class="ink soft square" aria-label={t("voice.customise")} title={t("voice.customise")} onclick={() => customise(current)}><Icon name="sliders" /></button>
          </div>
        {/if}
      </div>
    </aside>
  {/if}

  {#if draft}
    <section class="lab">
      <div class="heading">
        <h1>{t("lab.title")}</h1>
        <p class="dim">{t("lab.hint")}</p>
      </div>
      <ChainEditor inviting chain={draft.chain} onchange={setChain} onparam={setParam} ontoggle={setEnabled} />
    </section>
  {:else}
    <section>
      <div class="top">
        <label class="find"><Icon name="search" /><input bind:value={query} placeholder={t("voices.search")} aria-label={t("voices.search")} spellcheck="false" /></label>
        <button class="btn" onclick={importVoice}><Icon name="download" />{t("voices.import")}</button>
        <button class="btn main" onclick={create}><Icon name="plus" />{t("voices.new")}</button>
      </div>
      <div class="categories" onwheel={(event) => (event.currentTarget.scrollLeft += event.deltaY * (document.documentElement.dir === "rtl" ? -1 : 1))}>
        <button class="chip" aria-pressed={category === "all"} onclick={() => (category = "all")}>{t("voices.all")}</button>
        {#if favorites.length}<button class="chip" aria-pressed={category === "favorites"} onclick={() => (category = "favorites")}>{t("sounds.favorites")}</button>{/if}
        {#if mine.length}<button class="chip" aria-pressed={category === "mine"} onclick={() => (category = "mine")}>{t("voices.mine")}</button>{/if}
        {#each categories as name (name)}
          <button class="chip" aria-pressed={category === name} onclick={() => (category = name)}>{maybe(`category.${name}`, name)}</button>
        {/each}
      </div>
      {#key category}
        <Grid items={shown} minWidth={148} height={148}>
          {#snippet header()}<p class="dim small-text count">{tn("voices.count", shown.length)}</p>{/snippet}
          {#snippet item(voice: Voice, at: number)}
            <div data-tour={at === 1 ? "voices.pick" : undefined} class={["tile", { active: app.voice.current === voice.id && app.voice.on }]} style:--color={voice.color} role="presentation" oncontextmenu={(event) => openMenu(event, () => voiceMenu(voice), true)}>
              <button class="pick" aria-pressed={app.voice.current === voice.id && app.voice.on} title={aboutOf(voice)} onclick={() => chooseVoice(voice.id)}>
                <strong dir="auto">{nameOf(voice)}</strong>
                <span class="small-face"><Yapper look={voice.look} color={voice.color} open={app.voice.current === voice.id ? open : 0} /></span>
              </button>
              {#if voice.favorite}<span class="fav"><Icon name="heartFull" size={14} /></span>{/if}
              <button class="more" aria-label={t("sound.options", { title: nameOf(voice) })} onclick={(event) => openMenu(event, () => voiceMenu(voice))}><Icon name="more" /></button>
            </div>
          {/snippet}
        </Grid>
      {/key}
    </section>
  {/if}
</div>
</div>

<style>
  .whole {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .page {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  aside {
    position: relative;
    flex: none;
    display: flex;
    flex-direction: column;
    width: clamp(290px, 31vw, 400px);
    margin: 0 0 12px;
    margin-inline-start: 12px;
    border-radius: 26px;
    color: var(--ink);
    overflow: hidden;
    transition: background 0.3s;
  }
  .text {
    padding: 26px 28px 0;
  }
  .text h1 {
    font-size: clamp(32px, 3.6vw, 46px);
    font-weight: 820;
    letter-spacing: -0.045em;
    line-height: 0.98;
    overflow-wrap: anywhere;
  }
  .text p {
    margin-top: 10px;
    font-size: 15.5px;
    font-weight: 540;
    line-height: 1.35;
    opacity: 0.78;
  }
  .rename {
    width: calc(100% + 16px);
    margin: 14px -8px 8px;
    padding: 2px 8px;
    border: 0;
    border-radius: 12px;
    background: rgb(255 255 255 / 0.28);
    font-size: 32px;
    font-weight: 800;
    letter-spacing: -0.035em;
    outline: none;
    user-select: text;
  }
  .rename:focus {
    background: rgb(255 255 255 / 0.5);
  }
  .creature {
    flex: 1;
    min-height: 0;
    display: grid;
    /* Without a definite row the drawing ignores the height that is left and slides under the buttons. */
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
    padding: min(34px, 4vh) 40px 14px;
    container-type: size;
  }
  /* Rather no creature than a speck. */
  @container (max-height: 36px) {
    .creature :global(svg) {
      display: none;
    }
  }
  .creature :global(svg) {
    width: 100%;
    max-width: 290px;
    height: 100%;
    transform: var(--pose);
    transition: transform 0.3s var(--ease);
  }
  .controls {
    display: grid;
    gap: 10px;
    padding: 0 16px 16px;
  }
  .hint {
    padding: 0 10px;
    font-size: 13px;
    font-weight: 580;
    text-align: center;
  }
  .ink {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 9px;
    height: 48px;
    padding: 0 16px;
    border-radius: 16px;
    background: var(--ink);
    color: #fff;
    font-size: 15.5px;
    font-weight: 660;
    line-height: 1.12;
    text-align: center;
    transition: transform 0.14s var(--ease), background 0.14s;
  }
  .ink:active {
    transform: scale(0.97);
  }
  .ink.soft {
    background: rgb(20 14 8 / 0.13);
    color: var(--ink);
  }
  .ink.soft:hover {
    background: rgb(20 14 8 / 0.2);
  }
  .ink:disabled {
    opacity: 0.4;
  }
  .ink.small {
    height: 34px;
    padding: 0 12px;
    border-radius: 11px;
    font-size: 13.5px;
    background: rgb(20 14 8 / 0.13);
    color: var(--ink);
  }
  .square {
    flex: none;
    width: 48px;
    padding: 0;
  }
  .round {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: 12px;
    background: rgb(20 14 8 / 0.13);
  }
  :global([dir="rtl"]) .round :global(svg) {
    transform: scaleX(-1);
  }
  .controls .row {
    gap: 8px;
  }
  .key-row {
    align-items: start;
  }
  .key-row :global(.hotkey) {
    height: 48px;
    min-width: 0;
    background: rgb(20 14 8 / 0.08);
    border-radius: 16px;
  }
  .key-row :global(.dim),
  .key-row :global(.clash),
  .key-row :global(.clear) {
    color: rgb(20 14 8 / 0.7);
  }
  .key-row :global(.key) {
    background: rgb(255 255 255 / 0.45);
  }
  .key-row :global(.recording) {
    background: var(--ink);
    color: #fff;
  }

  section {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .lab {
    display: block;
    overflow-y: auto;
    padding: 8px 24px 24px;
  }
  .lab .heading {
    margin-bottom: 18px;
  }
  .lab .heading p {
    margin-top: 5px;
  }
  .lab {
    --card: var(--pane);
  }
  .top {
    display: flex;
    gap: 8px;
    padding: 6px 24px 10px;
  }
  .find {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 38px;
    padding: 0 12px;
    border-radius: 11px;
    background: var(--pane);
    color: var(--dim);
    min-width: 0;
  }
  .find:focus-within {
    background: var(--raised);
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: none;
    outline: none;
    color: var(--text);
    user-select: text;
  }
  .categories {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 0 20px 6px;
  }
  .count {
    padding: 6px 0 12px;
  }
  .tile {
    position: relative;
    height: 100%;
    border-radius: 20px;
    contain: layout style;
  }
  .pick {
    position: relative;
    display: grid;
    align-content: start;
    width: 100%;
    height: 100%;
    padding: 13px 14px;
    border-radius: inherit;
    background: var(--color);
    color: var(--ink);
    overflow: hidden;
    transition: transform 0.16s var(--ease);
  }
  .pick:active {
    transform: scale(0.965);
  }
  .pick strong {
    position: relative;
    z-index: 1;
    display: block;
    font-size: 15px;
    font-weight: 700;
    letter-spacing: -0.018em;
    line-height: 1.12;
    padding-inline-end: 16px;
  }
  .small-face {
    position: absolute;
    inset-inline-end: 8px;
    bottom: -14px;
    width: 92px;
    height: 92px;
    transition: transform 0.28s var(--ease);
  }
  .tile:hover .small-face,
  .active .small-face {
    transform: translateY(-11px) rotate(-3deg);
  }
  .active::after {
    content: "";
    position: absolute;
    inset: -4px;
    border: 3px solid var(--text);
    border-radius: 24px;
    pointer-events: none;
  }
  .more,
  .fav {
    position: absolute;
    top: 8px;
    inset-inline-end: 8px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 9px;
    color: var(--ink);
  }
  .more {
    opacity: 0;
  }
  .more:hover {
    background: rgb(20 14 8 / 0.13);
  }
  .tile:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .tile:hover .fav {
    opacity: 0;
  }

  /* A low window keeps its room for the creature and the gallery. */
  @media (max-height: 600px) {
    .text {
      padding: 16px 22px 0;
    }
    .text h1 {
      font-size: 28px;
    }
    .text p,
    .count {
      display: none;
    }
    .rename {
      margin-block: 8px;
      font-size: 24px;
    }
    .creature {
      padding: 8px 40px;
    }
    .controls {
      gap: 7px;
      padding: 0 12px 12px;
    }
    .ink,
    .key-row :global(.hotkey) {
      height: 42px;
    }
    .top {
      padding-block: 2px 6px;
    }
    .categories {
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
    }
    .categories .chip {
      flex: none;
    }
  }
</style>
