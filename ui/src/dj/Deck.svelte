<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import { clock, number, t, type Key } from "../lib/i18n.svelte";
  import { openMenu } from "../lib/menu.svelte";
  import { EFFECTS, PARTS, type EffectName, type Side } from "./api";
  import { COLORS, LETTERS, act, decks, keyColor, keyName, noteName, shifted } from "./decks.svelte";
  import Disc from "./Disc.svelte";
  import { hint } from "./keys.svelte";
  import Knob from "./Knob.svelte";
  import Overview from "./Overview.svelte";
  import { splitSong, stems } from "./split.svelte";

  let { side }: { side: Side } = $props();

  const deck = $derived(decks.state.decks[side]);
  const song = $derived(decks.on[side]);
  const picture = $derived(deck.track ? decks.pictures.get(deck.track) : undefined);
  const bpm = $derived(deck.bpm * (deck.tempo || 1));
  const key = $derived(song?.key ? shifted(song.key, deck.semitones) : null);
  const left = $derived(picture ? Math.max(0, (picture.sheet.duration - deck.at) / (deck.tempo || 1)) : 0);
  const unsure = $derived(!!song && song.heard > 0 && song.sure < 0.35);
  /** Where the part begins that everybody waits for. */
  const best = $derived.by(() => {
    const sections = picture?.sheet.sections ?? [];
    const most = Math.max(...sections.map((section) => section.energy));
    return sections.find((section) => section.label === "peak")?.from ?? sections.find((section) => section.energy >= most * 0.86)?.from ?? null;
  });
  const splitting = $derived(deck.track ? stems.busy[deck.track] : undefined);

  let amount = $state(0.55);

  /** A tap switches it, and a longer press lets it go again. */
  function hold(start: () => void, end: () => void, was: boolean) {
    const since = performance.now();
    start();
    const up = () => {
      if (performance.now() - since > 260 || was) end();
    };
    addEventListener("pointerup", up, { once: true });
  }

  const effect = (name: EffectName, on: boolean) => act({ do: "effect", deck: side, effect: name, on, amount });

  function setAmount(value: number) {
    amount = value;
    EFFECTS.forEach((name, at) => {
      if (deck.effects[at][0]) act({ do: "effect", deck: side, effect: name, on: null, amount: value });
    });
  }

  const loopName = (beats: number) => (beats >= 1 ? number(beats) : `1/${number(1 / beats)}`);
  const size = (times: number) => {
    const beats = Math.min(64, Math.max(1 / 32, deck.loopBeats * times));
    act({ do: "loopSize", deck: side, beats });
  };

  const gridMenu = () => [
    { label: t("dj.grid.half"), run: () => act({ do: "paceGrid", deck: side, twice: false }) },
    { label: t("dj.grid.double"), run: () => act({ do: "paceGrid", deck: side, twice: true }) },
    ...[1, 2, 3].map((beats, at) => ({ label: t("dj.grid.turn", { count: number(beats) }), divided: !at, stay: true, run: () => act({ do: "turnGrid", deck: side, beats }) })),
    { label: t("dj.grid.earlier"), divided: true, stay: true, run: () => act({ do: "shiftGrid", deck: side, by: -0.01 }) },
    { label: t("dj.grid.later"), stay: true, run: () => act({ do: "shiftGrid", deck: side, by: 0.01 }) },
  ];

  const moreMenu = () => [
    { label: t("dj.keyLock"), checked: deck.lock, stay: true, run: () => act({ do: "lock", deck: side, on: !decks.state.decks[side].lock }) },
    { label: t("dj.preview"), checked: deck.preview, stay: true, run: () => act({ do: "preview", deck: side, on: !decks.state.decks[side].preview }) },
    { label: t("dj.matchKey"), divided: true, run: () => act({ do: "matchKey", deck: side }) },
    ...[-1, 1].map((by) => ({ label: t(by < 0 ? "dj.keyDown" : "dj.keyUp"), stay: true, run: () => act({ do: "pitch", deck: side, semitones: decks.state.decks[side].semitones + by }) })),
    { label: t("dj.keyReset"), run: () => act({ do: "pitch", deck: side, semitones: 0 }) },
    { label: t("dj.unload"), divided: true, run: () => act({ do: "unload", deck: side }) },
  ];
</script>

<section class={["deck", { full: decks.full, over: decks.dragged?.over === side, flip: side === 1 }]} data-deck={side} style:--color={COLORS[side]} aria-label={t("dj.deck", { deck: LETTERS[side] })}>
  <header>
    <b class="letter">{LETTERS[side]}</b>
    <div class="grow">
      <strong class="clip" dir="auto">{song?.title ?? t("dj.empty")}</strong>
      <span class="dim small-text clip" dir="auto">{song ? (song.artist ?? " ") : t("dj.emptyHint")}</span>
    </div>
    {#if song}
      <button class={["fact num", { unsure }]} aria-haspopup="menu" title={unsure ? t("dj.unsure") : t("dj.grid.title")} onclick={(event) => openMenu(event, gridMenu)}>
        {#if unsure}<Icon name="warning" size={14} />{/if}{number(bpm, 1)}<small>BPM</small>
      </button>
      {#if key}<span class="fact num" title={noteName(key)}><i style:background={keyColor(key)}></i>{keyName(key)}</span>{/if}
      <span class="left num" title={t("dj.left")}>−{clock(left)}</span>
      <button class="btn icon small bare" aria-haspopup="menu" aria-label={t("dj.more")} title={t("dj.more")} onclick={(event) => openMenu(event, moreMenu)}><Icon name="more" /></button>
    {/if}
  </header>

  <Overview {side} />

  <div class="transport">
    <Disc {side} size={decks.full ? 76 : 104} />
    <button class="play" disabled={!deck.track} aria-label={deck.playing ? t("action.pause") : t("dj.play")} onclick={() => act({ do: "toggle", deck: side })}>
      <Icon name={deck.playing ? "pause" : "play"} size={decks.full ? 28 : 36} />{@render cap(`play${side}`)}
    </button>
    {#if decks.full}
      <button class="square" disabled={!deck.track} title={t("dj.cueAbout")} onpointerdown={() => {
        act({ do: "cue", deck: side, down: true });
        addEventListener("pointerup", () => act({ do: "cue", deck: side, down: false }), { once: true });
      }}>{t("dj.cue")}{@render cap(`cue${side}`)}</button>
      <button class="square" disabled={!deck.track} aria-pressed={deck.sync} title={t("dj.syncAbout")} onclick={() => act({ do: "sync", deck: side, on: !deck.sync })}>{t("dj.sync")}{@render cap(`sync${side}`)}</button>
      <Knob
        value={deck.tempo}
        min={0.84}
        max={1.16}
        rest={1}
        color="var(--color)"
        label={t("dj.tempo")}
        name={t("dj.tempo")}
        text={(value) => `${value >= 1 ? "+" : "−"}${number(Math.abs(value - 1) * 100, 1)}%`}
        onsend={(value) => act({ do: "tempo", deck: side, value })}
      />
    {:else}
      <div class="easy">
        <button class="btn" disabled={!deck.track} onclick={() => act({ do: "seek", deck: side, at: picture?.sheet.start ?? 0 })}><Icon name="reset" />{t("dj.fromStart")}</button>
        <button class="btn" disabled={best === null} onclick={() => best !== null && act({ do: "seek", deck: side, at: best })}><Icon name="bolt" />{t("dj.bestPart")}</button>
      </div>
    {/if}
  </div>

  {#if decks.full}
    <div class="line cues">
      {#each { length: 4 } as _, index (index)}
        {const cue = $derived(deck.cues[index])}
        <button
          class={["pad num", { set: cue !== null }]}
          disabled={!deck.track}
          title={cue === null ? t("dj.setCue") : t("dj.clearCue")}
          onclick={() => act({ do: "hot", deck: side, index })}
          oncontextmenu={(event) => (event.preventDefault(), act({ do: "clearHot", deck: side, index }))}
        ><b>{index + 1}</b>{#if cue !== null}{clock(cue)}{/if}{@render cap(`hot${side}${index}`)}</button>
      {/each}
      <button class="pad" disabled={!deck.playing} title={t("dj.brakeAbout")} onclick={() => act({ do: "brake", deck: side })}>{t("dj.style.brake")}{@render cap(`brake${side}`)}</button>
      <button class="pad" disabled={!deck.playing} title={t("dj.spinAbout")} onclick={() => act({ do: "spin", deck: side })}>{t("dj.style.spin")}{@render cap(`spin${side}`)}</button>
    </div>
    <div class="line loops">
      <button class="pad" disabled={!deck.track} aria-label={t("dj.back4")} title={t("dj.back4")} onclick={() => act({ do: "skip", deck: side, beats: -4 })}><Icon name="back" size={16} />4</button>
      <div class="joined">
        <button class="pad" disabled={!deck.track} aria-label={t("dj.shorter")} title={t("dj.shorter")} onclick={() => size(0.5)}>½</button>
        <button class="pad grow num" disabled={!deck.track} aria-pressed={!!deck.looped} title={t("dj.loop")} onclick={() => act({ do: "loop", deck: side, beats: deck.looped ? null : deck.loopBeats })}><Icon name="loop" size={16} />{loopName(deck.loopBeats)}{@render cap(`loop${side}`)}</button>
        <button class="pad" disabled={!deck.track} aria-label={t("dj.longer")} title={t("dj.longer")} onclick={() => size(2)}>2×</button>
      </div>
      <button class="pad ahead" disabled={!deck.track} aria-label={t("dj.ahead4")} title={t("dj.ahead4")} onclick={() => act({ do: "skip", deck: side, beats: 4 })}>4<Icon name="back" size={16} /></button>
      {#each [0.5, 0.25] as beats (beats)}
        <button class="pad num" disabled={!deck.track} title={t("dj.roll")} onpointerdown={() => {
          act({ do: "roll", deck: side, beats });
          addEventListener("pointerup", () => act({ do: "roll", deck: side, beats: null }), { once: true });
        }}>{t("dj.rollShort")} {loopName(beats)}</button>
      {/each}
    </div>
  {/if}

  {#if deck.split}
    <div class="line parts">
      {#each PARTS as part, at (part)}
        {const on = $derived(deck.parts[at] > 0.02)}
        <button class={["part", { on }]} aria-pressed={on} title={t("dj.partAbout")} onclick={() => act({ do: "part", deck: side, part: at, value: on ? 0 : 1 })} ondblclick={() => PARTS.forEach((_, other) => act({ do: "part", deck: side, part: other, value: other === at ? 1 : 0 }))}>
          {t(`dj.stem.${part}` as Key)}{#if at === 0}{@render cap(`voice${side}`)}{/if}
        </button>
      {/each}
    </div>
  {:else}
    <button class="line split" disabled={!deck.track || splitting !== undefined} onclick={() => deck.track && splitSong(deck.track)}>
      {#if splitting !== undefined}<i style:width="{splitting * 100}%"></i>{/if}
      <Icon name="scissors" size={16} /><span>{splitting !== undefined ? t("dj.splitting", { percent: number(splitting * 100) }) : t("dj.split")}</span>
    </button>
  {/if}

  {#if decks.full}
    <div class="line pads">
      {#each EFFECTS as name, at (name)}
        {const on = $derived(deck.effects[at][0])}
        <button class="pad" disabled={!deck.track} aria-pressed={on} title={t("dj.effectAbout")} onpointerdown={() => hold(() => effect(name, true), () => effect(name, false), on)} onkeydown={(event) => event.key === "Enter" && effect(name, !on)}>
          {t(`dj.effect.${name}` as Key)}{#if name === "echo"}{@render cap(`echo${side}`)}{/if}
        </button>
      {/each}
      <Knob value={amount} rest={0.55} size={34} color="var(--color)" label={t("dj.amount")} onsend={setAmount} />
    </div>
  {/if}
</section>

{#snippet cap(action: string)}{#if hint(action)}<kbd>{hint(action)}</kbd>{/if}{/snippet}

<style>
  .deck {
    display: flex;
    flex-direction: column;
    gap: 9px;
    min-width: 0;
    min-height: 0;
    padding: 12px 14px 14px;
    border-radius: 18px;
    background: var(--pane);
    transition: box-shadow 0.12s;
  }
  .full {
    gap: 7px;
    padding: 10px 12px 12px;
  }
  .over {
    box-shadow: inset 0 0 0 3px var(--color);
  }
  header {
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: 36px;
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
  .letter {
    display: grid;
    place-items: center;
    flex: none;
    width: 30px;
    height: 30px;
    border-radius: 9px;
    background: var(--color);
    color: var(--ink);
    font-size: 15px;
    font-weight: 760;
  }
  .fact {
    display: inline-flex;
    align-items: center;
    flex: none;
    gap: 5px;
    height: 26px;
    padding: 0 7px;
    border-radius: 8px;
    font-weight: 660;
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
    min-width: 46px;
    color: var(--dim);
    font-weight: 600;
    text-align: end;
  }
  .transport {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .flip .transport {
    flex-direction: row-reverse;
  }
  .play {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 104px;
    height: 88px;
    border-radius: 24px;
    background: var(--color);
    color: var(--ink);
    transition: transform 0.12s var(--ease), opacity 0.12s;
  }
  .full .play {
    width: 82px;
    height: 64px;
    border-radius: 18px;
  }
  .play:hover {
    transform: scale(1.03);
  }
  .play:active {
    transform: scale(0.95);
  }
  .square {
    position: relative;
    flex: 1;
    height: 64px;
    min-width: 0;
    max-width: 96px;
    border-radius: 18px;
    background: var(--raised);
    font-weight: 660;
    text-align: center;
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
    flex: 1;
    gap: 8px;
    min-width: 0;
  }
  .easy .btn {
    height: 40px;
    justify-content: flex-start;
    overflow: hidden;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .pad {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 32px;
    padding: 0 9px;
    border-radius: 9px;
    background: var(--raised);
    font-size: 12.5px;
    font-weight: 620;
    white-space: nowrap;
  }
  .pad:hover {
    background: var(--hover);
  }
  .pad:active,
  .pad[aria-pressed="true"] {
    background: var(--color);
    color: var(--ink);
  }
  .cues .num,
  .loops .joined {
    flex: 1;
  }
  .cues .pad b {
    color: var(--faint);
  }
  .cues .set {
    background: color-mix(in srgb, var(--color) 26%, var(--raised));
  }
  .cues .set b {
    color: inherit;
  }
  .joined {
    display: flex;
    gap: 2px;
  }
  .joined .pad:not(:last-child) {
    border-start-end-radius: 3px;
    border-end-end-radius: 3px;
  }
  .joined .pad:not(:first-child) {
    border-start-start-radius: 3px;
    border-end-start-radius: 3px;
  }
  .ahead :global(svg) {
    transform: scaleX(-1);
  }
  .pads .pad {
    flex: 1 1 auto;
    padding: 0 6px;
    min-width: 0;
  }
  .part {
    position: relative;
    flex: 1;
    height: 40px;
    border-radius: 12px;
    background: var(--raised);
    color: var(--faint);
    font-weight: 660;
    text-align: center;
    transition: background 0.14s, color 0.14s, transform 0.12s var(--ease);
  }
  .part.on {
    background: color-mix(in srgb, var(--color) 82%, var(--pane));
    color: var(--ink);
  }
  .part:active {
    transform: scale(0.96);
  }
  .full .part {
    height: 32px;
    border-radius: 9px;
    font-size: 13px;
  }
  .split {
    position: relative;
    justify-content: center;
    height: 40px;
    border-radius: 12px;
    background: var(--raised);
    color: var(--dim);
    font-weight: 600;
    overflow: hidden;
  }
  .split:hover {
    color: var(--text);
    background: var(--hover);
  }
  .full .split {
    height: 32px;
    border-radius: 9px;
    font-size: 13px;
  }
  .split:disabled {
    opacity: 1;
  }
  .split i {
    position: absolute;
    inset: 0 auto 0 0;
    background: color-mix(in srgb, var(--color) 34%, transparent);
    transition: width 0.4s;
  }
  .split span {
    position: relative;
  }
  kbd {
    position: absolute;
    top: -5px;
    inset-inline-end: -4px;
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
  @media (max-width: 900px) {
    .left {
      display: none;
    }
    .easy .btn {
      padding-inline: 10px;
      font-size: 13px;
    }
    .deck:not(.full) .play {
      width: 84px;
    }
    .line {
      flex-wrap: wrap;
      gap: 5px;
    }
    .pad {
      flex-grow: 1;
      padding: 0 6px;
      font-size: 12px;
    }
    .joined .grow {
      min-width: 46px;
    }
    .loops .joined {
      flex: 1 0 auto;
    }
    .full .part,
    .part {
      font-size: 12.5px;
    }
  }
</style>
