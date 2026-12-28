<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import { clock, number, t } from "../lib/i18n.svelte";
  import { openMenu } from "../lib/menu.svelte";
  import type { Side } from "./api";
  import { COLORS, act, decks } from "./decks.svelte";
  import DeckEffects from "./DeckEffects.svelte";
  import Disc from "./Disc.svelte";
  import { untilUp } from "./held.svelte";
  import { deckHint, hint } from "./keys.svelte";
  import Knob from "./Knob.svelte";
  import Overview from "./Overview.svelte";
  import Rack, { ICONS, type Drawer } from "./Rack.svelte";
  import Volume from "./Volume.svelte";
  import { LETTERS, isRight, keyColor, keyName, noteName, shifted } from "./rules";

  let { side }: { side: Side } = $props();

  const deck = $derived(decks.state.decks[side]);
  const song = $derived(decks.on[side]);
  const picture = $derived(deck.track ? decks.pictures.get(deck.track) : undefined);
  const bpm = $derived(deck.bpm * (deck.tempo || 1));
  const key = $derived(song?.key ? shifted(song.key, deck.semitones) : null);
  const left = $derived(picture ? Math.max(0, (picture.sheet.duration - deck.at) / (deck.tempo || 1)) : 0);
  const unsure = $derived(!!song && song.heard > 0 && song.sure < 0.35);
  /** Two on each side, so there is only half the height. */
  const slim = $derived(decks.state.count === 4);
  /** Where the part begins that everybody waits for. */
  const best = $derived.by(() => {
    const sections = picture?.sheet.sections ?? [];
    const most = Math.max(...sections.map((section) => section.energy));
    return sections.find((section) => section.label === "peak")?.from ?? sections.find((section) => section.energy >= most * 0.86)?.from ?? null;
  });

  const drawers = $derived<Drawer[]>(decks.full ? (slim ? ["cues", "parts", "effects", "looks", "speed", "tricks"] : ["effects", "looks", "speed", "tricks"]) : ["parts", "effects", "looks", "speed", "tricks"]);
  let wanted = $state<Drawer>("parts");
  const open = $derived(drawers.includes(wanted) ? wanted : drawers[0]);
  /** Something in a drawer is not as usual, even if the drawer is closed. */
  const touched = $derived<Record<Drawer, boolean>>({
    cues: !!deck.looped,
    parts: deck.parts.some((part) => part < 0.98),
    effects: deck.effects.some(([on]) => on),
    looks: deck.look !== null || deck.chain,
    speed: Math.abs(deck.tempo - 1) > 0.004 || deck.semitones !== 0,
    tricks: false,
  });
  let mixing = $state(false);

  const gridMenu = () => [
    { label: t("dj.grid.half"), run: () => act({ do: "paceGrid", deck: side, twice: false }) },
    { label: t("dj.grid.double"), run: () => act({ do: "paceGrid", deck: side, twice: true }) },
    ...[1, 2, 3].map((beats, at) => ({ label: t("dj.grid.turn", { count: number(beats) }), divided: !at, stay: true, run: () => act({ do: "turnGrid", deck: side, beats }) })),
    { label: t("dj.grid.earlier"), divided: true, stay: true, run: () => act({ do: "shiftGrid", deck: side, by: -0.01 }) },
    { label: t("dj.grid.later"), stay: true, run: () => act({ do: "shiftGrid", deck: side, by: 0.01 }) },
  ];

  const moreMenu = () => [
    { label: t("dj.moreEffects"), icon: "sliders" as const, run: () => (mixing = true) },
    { label: t("dj.fromStart"), icon: "reset" as const, run: () => act({ do: "seek", deck: side, at: picture?.sheet.start ?? 0 }) },
    { label: t("dj.keyLock"), checked: deck.lock, divided: true, stay: true, run: () => act({ do: "lock", deck: side, on: !decks.state.decks[side].lock }) },
    { label: t("dj.preview"), checked: deck.preview, stay: true, run: () => act({ do: "preview", deck: side, on: !decks.state.decks[side].preview }) },
    { label: t("dj.matchKey"), run: () => act({ do: "matchKey", deck: side }) },
    { label: t("dj.unload"), divided: true, run: () => act({ do: "unload", deck: side }) },
  ];

  /** The keyboard plays the deck that was touched last on each side. */
  const touch = () => (decks.hands[side % 2] = side);
</script>

{#snippet cap(key: string)}{#if key}<kbd>{key}</kbd>{/if}{/snippet}

{#snippet facts()}
  {#if song}
    <button class={["fact num", { unsure }]} aria-haspopup="menu" aria-label="{number(bpm, 1)} BPM" title={unsure ? t("dj.unsure") : `BPM  ·  ${t("dj.grid.title")}`} onclick={(event) => openMenu(event, gridMenu)}>
      {#if unsure}<Icon name="warning" size={14} />{/if}{number(bpm, slim ? 0 : 1)}{#if !slim}<small>BPM</small>{/if}
    </button>
    {#if key}<span class="fact num" title={noteName(key)}><i style:background={keyColor(key)}></i>{keyName(key)}</span>{/if}
    {#if !slim}<span class="left num" title={t("dj.left")}>−{clock(left)}</span>{/if}
    <button class="dots" aria-haspopup="menu" aria-label="{t('dj.more')} {LETTERS[side]}" title={t("dj.more")} onclick={(event) => openMenu(event, moreMenu)}><Icon name="more" /></button>
  {/if}
{/snippet}

{#snippet tabs()}
  <div class="tabs" role="tablist" aria-label={t("dj.drawers")} data-tour={side ? undefined : "decks.drawers"}>
    {#each drawers as drawer (drawer)}
      <button role="tab" aria-selected={open === drawer} aria-label={t(`dj.drawer.${drawer}`)} title={slim ? t(`dj.drawer.${drawer}`) : undefined} onclick={() => (wanted = drawer)}>
        <span class="clip">{t(`dj.drawer.${drawer}`)}</span><Icon name={ICONS[drawer]} size={slim ? 17 : 16} />
        {#if touched[drawer]}<i></i>{/if}
      </button>
    {/each}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class={["deck", { full: decks.full, slim, over: decks.dragged?.over === side, flip: isRight(side) }]}
  data-deck={side}
  style:--color={COLORS[side]}
  aria-label={t("dj.deck", { deck: LETTERS[side] })}
  onpointerdowncapture={touch}
>
  <header>
    <b class="letter">{LETTERS[side]}{#if slim && decks.hands[side % 2] !== side}{@render cap(hint(`other${side % 2}`))}{/if}</b>
    <div class="grow">
      <strong class="clip" dir="auto">{song?.title ?? t("dj.empty")}</strong>
      <span class="dim small-text clip" dir="auto">{song ? (song.artist ?? " ") : t("dj.emptyHint")}</span>
    </div>
    {@render facts()}
  </header>

  <div class="disc"><Disc {side} /></div>

  <div class="main">
    <Overview {side} />
    {#if !decks.full}<Volume {side} />{/if}
    <div class="buttons">
      <button class="play" disabled={!deck.track} aria-label="{deck.playing ? t('action.pause') : t('dj.play')} {LETTERS[side]}" onclick={() => act({ do: "toggle", deck: side })}>
        <Icon name={deck.playing ? "pause" : "play"} size={slim ? 24 : decks.full ? 28 : 38} />{@render cap(deckHint("play", side))}
      </button>
      {#if decks.full}
        {#if !slim}<button class="square" disabled={!deck.track} title={t("dj.cueAbout")} onpointerdown={() => {
          act({ do: "cue", deck: side, down: true });
          untilUp(() => act({ do: "cue", deck: side, down: false }));
        }}>{t("dj.cue")}{@render cap(deckHint("cue", side))}</button>{/if}
        <button class="square" disabled={!deck.track} aria-pressed={deck.sync} title={t("dj.syncAbout")} onclick={() => act({ do: "sync", deck: side, on: !deck.sync })}>{t("dj.sync")}{@render cap(deckHint("sync", side))}</button>
        {#if !slim}<Knob
          value={deck.tempo}
          min={0.84}
          max={1.16}
          rest={1}
          color="var(--color)"
          label="{t('dj.tempo')} {LETTERS[side]}"
          name={t("dj.tempo")}
          text={(value) => `${value >= 1 ? "+" : "−"}${number(Math.abs(value - 1) * 100, 1)}%`}
          onsend={(value) => act({ do: "tempo", deck: side, value })}
        />{/if}
      {:else if slim}
        <button class="square" disabled={best === null} aria-label={t("dj.bestPart")} title={t("dj.bestPart")} onclick={() => best !== null && act({ do: "seek", deck: side, at: best })}><Icon name="bolt" size={20} /></button>
      {:else}
        <div class="easy">
          <button class="btn" disabled={best === null} onclick={() => best !== null && act({ do: "seek", deck: side, at: best })}><Icon name="bolt" /><span class="clip">{t("dj.bestPart")}</span></button>
          <button class="btn" disabled={!deck.track} onclick={() => act({ do: "seek", deck: side, at: picture?.sheet.start ?? 0 })}><Icon name="reset" /><span class="clip">{t("dj.fromStart")}</span></button>
        </div>
      {/if}
      {#if slim}{@render tabs()}{/if}
    </div>
    {#if decks.full && !slim}
      <div class="cues">
        {#each { length: 4 } as _, index (index)}
          {const cue = $derived(deck.cues[index])}
          <button
            class={["num", { set: cue !== null }]}
            disabled={!deck.track}
            aria-label="{cue === null ? t('dj.setCue') : clock(cue)} {index + 1}"
            title={cue === null ? t("dj.setCue") : t("dj.clearCue")}
            onclick={() => act({ do: "hot", deck: side, index })}
            oncontextmenu={(event) => (event.preventDefault(), act({ do: "clearHot", deck: side, index }))}
          >{cue === null ? index + 1 : clock(cue)}{@render cap(deckHint("hot", side, String(index)))}</button>
        {/each}
      </div>
    {/if}
  </div>

  <div class="rows">
    {#if decks.full && !slim}
      <Rack {side} open="cues" onmore={() => {}} />
      <Rack {side} open="parts" onmore={() => {}} />
    {/if}
    {#if !slim}{@render tabs()}{/if}
    <Rack {side} {open} {slim} onmore={() => (mixing = true)} />
  </div>
</section>

{#if mixing}<DeckEffects {side} onclose={() => (mixing = false)} />{/if}

<style>
  .deck {
    --disc: clamp(104px, min(19.2vh, 15vw), 330px);
    --overview: clamp(34px, 5.2vh, 64px);
    container: deck / inline-size;
    position: relative;
    display: grid;
    grid-template: "head head" auto "disc main" auto "rows rows" auto / auto minmax(0, 1fr);
    align-content: space-between;
    gap: 10px 14px;
    min-width: 0;
    min-height: 0;
    padding: 12px 14px 14px;
    border-radius: 20px;
    background: var(--pane);
  }
  .flip {
    grid-template: "head head" auto "main disc" auto "rows rows" auto / minmax(0, 1fr) auto;
  }
  .full {
    --disc: clamp(104px, min(17.6vh, 15vw), 300px);
    --overview: clamp(26px, 4vh, 54px);
    gap: 8px 12px;
    padding: 10px 12px 12px;
  }
  .slim {
    --disc: clamp(80px, min(13vh, 10.5vw), 230px);
    --overview: clamp(18px, 3vh, 44px);
    grid-template: "disc head" auto "disc main" minmax(0, 1fr) "rows rows" auto / auto minmax(0, 1fr);
    gap: 5px 11px;
    padding: 9px 11px 10px;
    border-radius: 18px;
  }
  .slim.flip {
    grid-template: "head disc" auto "main disc" minmax(0, 1fr) "rows rows" auto / minmax(0, 1fr) auto;
  }
  .over {
    box-shadow: inset 0 0 0 3px var(--color);
  }
  header {
    grid-area: head;
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    min-height: 36px;
  }
  .slim header {
    gap: 7px;
    min-height: 30px;
  }
  .disc {
    grid-area: disc;
    align-self: center;
  }
  .main {
    grid-area: main;
    display: flex;
    flex-direction: column;
    gap: 9px;
    min-width: 0;
  }
  .full .main {
    gap: 7px;
  }
  .slim .main {
    gap: 6px;
  }
  .rows {
    grid-area: rows;
    display: flex;
    flex-direction: column;
    gap: 7px;
    min-width: 0;
  }
  .full:not(.slim) .rows :global(.rack) {
    --tall: clamp(32px, 3.6vh, 48px);
  }
  .slim .rows {
    margin-top: 3px;
  }
  header strong,
  header .grow span {
    display: block;
    line-height: 18px;
  }
  header strong {
    font-size: 15px;
    font-weight: 660;
  }
  .slim header strong,
  .slim header .grow span {
    line-height: 16px;
  }
  .slim header strong {
    font-size: 14px;
  }
  .slim header .grow span {
    font-size: 12.5px;
  }
  .letter {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: 10px;
    background: var(--color);
    color: var(--ink);
    font-size: 16px;
    font-weight: 760;
  }
  .slim .letter {
    width: 28px;
    height: 28px;
    border-radius: 9px;
    font-size: 14.5px;
  }
  .fact {
    display: inline-flex;
    align-items: center;
    flex: none;
    gap: 5px;
    height: 26px;
    padding: 0 6px;
    border-radius: 8px;
    font-weight: 660;
  }
  .slim .fact {
    padding: 0 3px;
    font-size: 13px;
  }
  button.fact:hover {
    background: var(--hover);
  }
  .fact small {
    font-size: 10.5px;
    color: var(--dim);
  }
  .fact i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
  }
  .unsure {
    background: var(--hover);
  }
  .left {
    flex: none;
    min-width: 44px;
    color: var(--dim);
    font-weight: 600;
    text-align: end;
  }
  .dots {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 28px;
    border-radius: 9px;
    color: var(--dim);
  }
  .dots:hover {
    background: var(--raised);
    color: var(--text);
  }
  .buttons {
    display: flex;
    align-items: stretch;
    flex: 1;
    gap: 8px;
    min-height: 48px;
  }
  .slim .buttons {
    gap: 5px;
    min-height: 34px;
  }
  .play {
    position: relative;
    display: grid;
    place-items: center;
    flex: 1 1 64px;
    min-width: 56px;
    max-width: 340px;
    border-radius: 22px;
    background: var(--color);
    color: var(--ink);
    transition: transform 0.12s var(--ease), opacity 0.12s;
  }
  .full .play {
    flex: 1.5 1 60px;
    border-radius: 17px;
  }
  .slim .play {
    flex: 0 0 clamp(46px, 14cqw, 130px);
    border-radius: 12px;
  }
  .play:hover {
    transform: scale(1.025);
  }
  .play:active {
    transform: scale(0.95);
  }
  .square {
    position: relative;
    display: grid;
    place-items: center;
    flex: 1 1 44px;
    min-width: 0;
    border-radius: 17px;
    background: var(--raised);
    font-weight: 660;
  }
  .slim .square {
    flex: 0 0 auto;
    min-width: clamp(38px, 9cqw, 84px);
    padding: 0 8px;
    border-radius: 12px;
    font-size: 13px;
  }
  .square:hover {
    background: var(--hover);
  }
  .square:active,
  .square[aria-pressed="true"] {
    background: color-mix(in srgb, var(--color) 26%, var(--raised));
    color: var(--color);
  }
  :global([data-theme="light"]) .square[aria-pressed="true"] {
    color: var(--text);
  }
  button:disabled {
    opacity: 0.38;
    pointer-events: none;
  }
  .easy {
    display: grid;
    flex: 1 1 auto;
    gap: 8px;
    min-width: 0;
  }
  .easy .btn {
    height: auto;
    min-height: 34px;
    min-width: 0;
    gap: 7px;
    padding-inline: 11px;
    justify-content: flex-start;
    font-size: 13px;
  }
  .cues {
    display: flex;
    gap: 5px;
    height: 32px;
  }
  .cues button {
    position: relative;
    flex: 1;
    min-width: 0;
    border-radius: 9px;
    background: var(--raised);
    color: var(--faint);
    font-size: 13px;
    font-weight: 660;
    text-align: center;
  }
  .cues button:hover {
    background: var(--hover);
  }
  .cues .set {
    background: color-mix(in srgb, var(--color) 82%, var(--pane));
    color: var(--ink);
  }
  .cues .set:hover {
    background: var(--color);
  }

  .tabs {
    display: flex;
    gap: 2px;
    min-width: 0;
  }
  /* Where the words are too long for the row, the pictures wrap out of sight. */
  .tabs button {
    position: relative;
    display: flex;
    flex-flow: row-reverse wrap;
    align-content: flex-start;
    align-items: center;
    justify-content: center;
    flex: 1 1 auto;
    gap: 6px;
    min-width: 0;
    height: 28px;
    padding: 0 7px;
    border-radius: 9px;
    color: var(--dim);
    font-size: 13px;
    font-weight: 600;
    overflow: hidden;
    transition: background 0.12s, color 0.12s;
  }
  .tabs span {
    max-width: 100%;
    line-height: 28px;
  }
  .tabs button:hover {
    color: var(--text);
  }
  .tabs [aria-selected="true"] {
    background: var(--raised);
    color: var(--text);
  }
  .tabs i {
    position: absolute;
    top: 3px;
    right: 3px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--color);
  }
  .slim .tabs span {
    display: none;
  }
  .slim .tabs {
    flex: 1;
    align-items: center;
    gap: 1px;
  }
  .slim .tabs button {
    height: 100%;
    max-height: 40px;
    padding: 0;
    flex-wrap: nowrap;
  }
  kbd {
    position: absolute;
    top: -5px;
    right: -4px;
    min-width: 19px;
    padding: 1px 5px;
    border-radius: 6px;
    background: var(--solid);
    color: var(--on-solid);
    font: 700 11px/16px inherit;
    font-family: inherit;
    text-align: center;
    z-index: 2;
  }
  .letter kbd {
    top: auto;
    right: -8px;
    bottom: -9px;
  }
  @container deck (min-width: 720px) {
    .slim .tabs span {
      display: block;
    }
  }
  @container deck (max-width: 372px) {
    .left {
      display: none;
    }
    .square {
      font-size: 13px;
    }
    .easy .btn {
      gap: 5px;
      padding-inline: 8px;
    }
  }
</style>
