<script lang="ts">
  // The mixer between the decks, and the buttons that do it all.
  import Icon from "../components/Icon.svelte";
  import { number, t, type Key } from "../lib/i18n.svelte";
  import { DROPS, STYLES, type DropKind, type Side, type Style } from "./api";
  import { CLASSIC, DROP_COLORS, DROP_ICONS, EPIC, STYLE_ICONS } from "./choices";
  import { COLORS, act, decks, mix } from "./decks.svelte";
  import { untilUp } from "./held.svelte";
  import { hint } from "./keys.svelte";
  import { placeOf, slides } from "./loud";
  import Knob from "./Knob.svelte";
  import Picker, { type Choice } from "./Picker.svelte";
  import { LETTERS, isRight, share, waiting } from "./rules";
  import Weave from "./Weave.svelte";

  const desk = $derived(decks.state);
  const blend = $derived(desk.blend);
  const from = $derived(blend?.from ?? decks.front);
  const to = $derived(blend?.to ?? decks.next);
  const canMix = $derived(!!blend || (to !== null && (decks.playing || !!desk.decks[from].track)));
  const others = $derived(waiting(desk));
  const loaded = $derived(decks.sides.filter((side) => desk.decks[side].track).length);
  const slim = $derived(desk.count === 4);

  let picking = $state<{ what: "styles" | "drops"; anchor: HTMLElement } | null>(null);
  const pick = (what: "styles" | "drops") => (event: MouseEvent) => (picking = { what, anchor: event.currentTarget as HTMLElement });

  const styleOf = (style: Style): Choice => ({
    id: style, icon: STYLE_ICONS[style], name: t(`dj.style.${style}` as Key), note: t(`dj.styleNote.${style}` as Key), color: EPIC[style], chosen: decks.style === style, run: () => void (decks.style = style),
  });
  const dropOf = (kind: DropKind): Choice => ({
    id: kind, icon: DROP_ICONS[kind], name: t(`dj.dropKind.${kind}` as Key), note: t(`dj.dropNote.${kind}` as Key), color: DROP_COLORS[kind], chosen: (decks.drop ?? desk.dropKind) === kind, run: () => void (decks.drop = kind),
  });
  const groups = $derived<{ name?: string; items: Choice[] }[]>(
    picking?.what === "drops"
      ? [{ items: DROPS.map(dropOf) }]
      : [
          { items: [{ id: "auto", icon: "wand" as const, name: t("dj.style.auto"), note: t("dj.style.autoNote"), chosen: decks.style === null, run: () => void (decks.style = null) }] },
          { name: t("dj.stylesEpic"), items: STYLES.filter((style) => style in EPIC).map(styleOf) },
          { name: t("dj.stylesClassic"), items: CLASSIC.map(styleOf) },
        ],
  );

  const style = $derived(blend?.style ?? decks.style);
  const status = $derived(blend && blend.wait > 0 ? t("dj.mixIn", { count: number(Math.ceil(blend.wait)) }) : style ? t(`dj.style.${style}` as Key) : t("dj.style.auto"));

  // A drop has three parts: it builds up while it is held, it hits, and it finds its way back.
  let hit = $state(false);
  let landed: ReturnType<typeof setTimeout> | undefined;
  const phase = $derived<"rest" | "tension" | "hit" | "landing">(desk.tension !== null ? "tension" : desk.landing !== null ? "landing" : hit ? "hit" : "rest");
  const said = $derived({ rest: t("dj.dropHold"), tension: t("dj.dropLetGo"), hit: t("dj.dropBoom"), landing: t("dj.dropLanding") }[phase]);
  $effect(() => {
    if (desk.landing !== null) hit = false;
  });
  $effect(() => () => clearTimeout(landed));
  function drop(down: boolean) {
    act({ do: "drop", down, kind: down ? decks.drop : null });
    clearTimeout(landed);
    hit = !down;
    if (hit) landed = setTimeout(() => (hit = false), 6000);
  }

  const kill = (deck: Side, band: number) => act({ do: "band", deck, band, value: desk.decks[deck].bands[band] > 0.02 ? 0 : 1 });
  const db = (value: number) => (value < 0.01 ? "−∞" : `${value >= 1 ? "+" : "−"}${number(Math.abs(20 * Math.log10(value)), 1)} dB`);
  const faders = ([0, 1, 2, 3] as Side[]).map((side) => slides((value) => act({ do: "volume", deck: side, value })));
  const BANDS: [number, Key][] = [[2, "dj.high"], [1, "dj.mid"], [0, "dj.low"]];
  /** Those of the left side first, like the decks. */
  const channels = $derived(slim ? ([0, 2, 1, 3] as Side[]) : ([0, 1] as Side[]));
  const ends = $derived(slim ? ([[0, 2], [1, 3]] as Side[][]) : ([[0], [1]] as Side[][]));
</script>

<section class={["center", { full: decks.full, slim }]} aria-label={t("tab.mixer")}>
  {#if decks.full}
    <div class="channels">
      {#each channels as side, at (side)}
        {#if slim && at === 2}
          <div class="names" aria-hidden="true">{#each [...BANDS.map(([, name]) => name), "dj.filter" as const] as name (name)}<span>{t(name)}</span>{/each}</div>
        {/if}
        {const deck = $derived(desk.decks[side])}
        <div class={["channel", { flip: isRight(side) }]} style:--color={COLORS[side]}>
          <div class="knobs">
            {#each BANDS as [band, name] (band)}
              <Knob value={deck.bands[band]} max={2} rest={1} size={slim ? 32 : 36} color="var(--color)" label="{t(name)} {LETTERS[side]}" name={t(name)} text={db} killed={deck.bands[band] < 0.02} onsend={(value) => act({ do: "band", deck: side, band, value })} onkill={() => kill(side, band)} />
            {/each}
            <Knob value={deck.sweep} min={-1} max={1} size={slim ? 32 : 36} color="var(--color)" label="{t('dj.filter')} {LETTERS[side]}" name={t("dj.filter")} text={(value) => (value ? `${value > 0 ? "↑" : "↓"} ${number(Math.abs(value) * 100)}%` : t("dj.off"))} onsend={(value) => act({ do: "sweep", deck: side, value })} />
          </div>
          <label class="volume">
            <i class="level" style:transform="scaleY({Math.min(1, Math.sqrt(deck.level))})"></i>
            <i class="usual"></i>
            <i class="handle" style:bottom="calc({placeOf(deck.volume) * 100}% - {placeOf(deck.volume) * 22}px)"><b class="num">{deck.volume === 1 ? LETTERS[side] : number(deck.volume * 100)}</b></i>
            <input {...faders[side]} value={placeOf(deck.volume)} aria-label="{t('dj.volume')} {LETTERS[side]}" aria-valuetext="{number(deck.volume * 100)}%" title="{t('dj.volume')} {LETTERS[side]}  ·  {number(deck.volume * 100)}%" />
          </label>
        </div>
      {/each}
    </div>
  {/if}

  <div class="cross" dir="ltr" style:--a={COLORS[0]} style:--b={COLORS[1]} style:--at={desk.fader}>
    {@render end(0)}
    <label>
      <i class="rail"></i>
      <i class="grip"></i>
      <input type="range" min="0" max="1" step="0.005" value={desk.fader} aria-label={t("dj.fader")} oninput={(event) => act({ do: "fader", value: event.currentTarget.valueAsNumber })} ondblclick={() => act({ do: "fader", value: 0.5 })} />
    </label>
    {@render end(1)}
  </div>

  <div class="big">
    {#if desk.weave}
      <Weave weave={desk.weave} slim={decks.full} />
    {:else}
      <div class="mix" data-tour="dj.mix">
        <button
          class={["go", { going: blend && blend.wait <= 0, waiting: blend && blend.wait > 0 }]}
          disabled={!canMix}
          style:--from={COLORS[from]}
          style:--to={COLORS[to ?? from]}
          style:--at={blend?.at ?? 0}
          title={t("dj.mixAbout")}
          onclick={mix}
        >
          <span>{t("dj.mix")}</span>
          <small><Icon name={style ? STYLE_ICONS[style] : "wand"} size={16} /><span class="clip">{status}</span></small>
          {#if hint("mix")}<kbd>{hint("mix")}</kbd>{/if}
        </button>
        {#if blend}
          <button class="side" aria-label={t("action.cancel")} title={t("action.cancel")} onclick={() => act({ do: "cancelMix" })}><Icon name="close" size={20} /></button>
        {:else}
          <button class="side" aria-haspopup="menu" aria-label={t("dj.styles")} title={t("dj.styles")} onclick={pick("styles")}><Icon name="chevron" size={20} /></button>
        {/if}
        {#if slim && !blend && others.length > 1}
          <div class="next" role="radiogroup" aria-label={t("dj.nextDeck")} title={t("dj.nextDeck")}>
            {#each others as side (side)}
              <button role="radio" aria-checked={to === side} style:--color={COLORS[side]} aria-label={t("dj.deck", { deck: LETTERS[side] })} onclick={() => (decks.target = side)}>{LETTERS[side]}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    <div class="dropper" data-tour="dj.drop">
      <button
        class={["drop", phase]}
        disabled={!decks.playing || !!blend}
        style:--at={desk.tension ?? 0}
        style:--back={desk.landing ?? 0}
        title={t("dj.dropAbout")}
        onpointerdown={(event) => {
          if (event.button !== 0) return;
          drop(true);
          untilUp(() => drop(false));
        }}
        onkeydown={(event) => event.key === "Enter" && !event.repeat && drop(true)}
        onkeyup={(event) => event.key === "Enter" && drop(false)}
      >
        <i></i><span>{t("dj.drop")}</span><small aria-live="polite">{said}</small>
        <em aria-hidden="true"><b></b><b></b><b></b></em>
        {#if hint("drop")}<kbd>{hint("drop")}</kbd>{/if}
      </button>
      <button class="side" aria-haspopup="menu" aria-label={t("dj.drops")} title="{t('dj.drops')}: {t(`dj.dropKind.${decks.drop ?? desk.dropKind}` as Key)}" onclick={pick("drops")}><Icon name={DROP_ICONS[decks.drop ?? desk.dropKind]} size={19} /></button>
    </div>

    {#if !desk.weave}
      <button class="all" data-tour="decks.weave" disabled={loaded < 2} title={t("dj.weaveAbout")} onclick={() => act({ do: "weave", on: true })}>
        <svg viewBox="0 0 120 40" preserveAspectRatio="none" aria-hidden="true">
          {#each COLORS as color, at (color)}<path style:--turn={at} stroke={color} d="M-60 20 q15 -26 30 0 t30 0 t30 0 t30 0 t30 0 t30 0 t30 0 t30 0" />{/each}
        </svg>
        <span><strong>{t("dj.weave")}</strong><small>{loaded < 2 ? t("dj.weaveNeeds") : t("dj.weaveNote")}</small></span>
        {#if hint("weave")}<kbd>{hint("weave")}</kbd>{/if}
      </button>
    {/if}
  </div>
</section>

{#if picking}<Picker label={t(picking.what === "drops" ? "dj.drops" : "dj.styles")} anchor={picking.anchor} {groups} wide={picking.what === "styles"} onclose={() => (picking = null)} />{/if}

{#snippet end(at: number)}
  {const letters = $derived(ends[at])}
  {const name = $derived(t(slim ? (at ? "dj.onlyRight" : "dj.onlyLeft") : "dj.onlyDeck", { deck: LETTERS[letters[0]] }))}
  <button class="end" aria-label={name} title={name} style:opacity={0.35 + 0.65 * share(letters[0], desk.fader)} onclick={() => act({ do: "fader", value: at })}>
    {#each letters as side (side)}<b style:background={COLORS[side]}>{LETTERS[side]}</b>{/each}
  </button>
{/snippet}

<style>
  .center {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    gap: 10px;
    min-width: 0;
    min-height: 0;
  }
  .channels {
    flex: 1;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    min-height: 0;
  }
  .channel {
    display: flex;
    gap: 6px;
    min-height: 0;
    padding: 9px 8px 7px;
    border-radius: 18px;
    background: var(--pane);
  }
  .flip {
    flex-direction: row-reverse;
  }
  .knobs {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    min-height: 0;
  }
  .volume {
    position: relative;
    flex: none;
    width: 40px;
    border-radius: 11px;
    background: var(--raised);
    overflow: hidden;
  }
  .level {
    position: absolute;
    inset: 0;
    background: color-mix(in srgb, var(--color) 60%, var(--raised));
    transform-origin: bottom;
    will-change: transform;
  }
  /* 100% is in the middle. */
  .usual {
    position: absolute;
    inset: calc(50% - 1px) 6px auto;
    height: 2px;
    border-radius: 2px;
    background: var(--faint);
  }
  .handle {
    position: absolute;
    inset-inline: 3px;
    display: grid;
    place-items: center;
    height: 22px;
    border-radius: 8px;
    background: var(--color);
    color: var(--ink);
    font-size: 12px;
    font-style: normal;
  }
  .volume input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    -webkit-appearance: none;
    appearance: none;
    writing-mode: vertical-lr;
    direction: rtl;
    opacity: 0;
    touch-action: none;
  }
  .volume:has(input:focus-visible),
  .cross label:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .cross {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px;
    border-radius: 18px;
    background: var(--pane);
  }
  .end {
    display: flex;
    flex: none;
    gap: 2px;
    border-radius: 11px;
    color: var(--ink);
    overflow: hidden;
    transition: transform 0.12s var(--ease);
  }
  .end:active {
    transform: scale(0.94);
  }
  .end b {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    font-weight: 760;
  }
  .slim .end b {
    width: 27px;
  }
  .cross label {
    position: relative;
    flex: 1;
    height: 36px;
    border-radius: 11px;
  }
  .rail {
    position: absolute;
    inset: 13px 4px;
    border-radius: 9px;
    background: linear-gradient(90deg, var(--a), var(--raised) 50%, var(--b));
  }
  .grip {
    position: absolute;
    inset: 0 auto 0 calc(var(--at) * (100% - 30px));
    width: 30px;
    border-radius: 10px;
    background: var(--solid);
    box-shadow: 0 2px 8px rgb(0 0 0 / 0.4);
  }
  .grip::after {
    content: "";
    position: absolute;
    inset: 9px 14px;
    border-radius: 2px;
    background: var(--on-solid);
  }
  .cross input {
    position: absolute;
    inset: 0;
    width: 100%;
    margin: 0;
    opacity: 0;
    touch-action: none;
  }
  .big {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 8px;
  }
  .mix {
    position: relative;
    display: flex;
    flex: 1;
    gap: 3px;
    min-width: 0;
  }
  .go {
    position: relative;
    flex: 1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 2px;
    min-width: 0;
    min-height: 84px;
    border-radius: 24px 6px 6px 24px;
    /* It fills with the colour of the song that comes in. */
    background: linear-gradient(90deg, var(--to) calc(var(--at) * 100%), var(--from) calc(var(--at) * 100%));
    color: var(--ink);
    transition: transform 0.12s var(--ease);
  }
  .go:active {
    transform: scale(0.98);
  }
  .go > span {
    font-size: clamp(30px, 4.3vh, 64px);
    font-weight: 780;
    letter-spacing: -0.02em;
    line-height: 1.08;
  }
  .go small {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 0 10px;
    font-size: 13.5px;
    font-weight: 640;
  }
  .waiting > span {
    animation: wait 0.5s ease-in-out infinite alternate;
  }
  @keyframes wait {
    to {
      opacity: 0.4;
    }
  }
  .side {
    display: grid;
    place-items: center;
    flex: none;
    width: 46px;
    border-radius: 6px 24px 24px 6px;
    background: var(--raised);
    transition: background 0.12s;
  }
  .side:hover {
    background: var(--hover);
  }
  /* The decks that wait. The one that comes next stands out. */
  .next {
    position: absolute;
    top: 8px;
    left: 9px;
    display: flex;
    gap: 3px;
  }
  .next button {
    display: grid;
    place-items: center;
    width: 26px;
    height: 24px;
    border-radius: 8px;
    background: rgb(0 0 0 / 0.14);
    color: var(--ink);
    font-size: 13px;
    font-weight: 760;
  }
  .next button:hover {
    background: rgb(0 0 0 / 0.24);
  }
  .next [aria-checked="true"] {
    background: var(--color);
    box-shadow: 0 0 0 2px var(--ink);
  }
  .dropper {
    display: flex;
    flex: none;
    gap: 3px;
    height: clamp(56px, 7.4vh, 104px);
  }
  .dropper .side {
    border-radius: 6px 18px 18px 6px;
  }
  .drop {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 1;
    gap: 9px;
    min-width: 0;
    padding: 0 8px 5px;
    border-radius: 18px 6px 6px 18px;
    background: var(--raised);
    touch-action: none;
  }
  .drop:hover {
    background: var(--hover);
  }
  .drop > i {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--accent);
    opacity: 0;
  }
  .tension > i {
    opacity: 1;
    clip-path: inset(0 calc(24% - var(--at) * 24%) round 14px);
  }
  .hit > i {
    opacity: 1;
    animation: boom 0.42s var(--ease);
  }
  .landing > i {
    opacity: calc(0.4 - var(--back) * 0.4);
  }
  @keyframes boom {
    from {
      background: #fff;
      transform: scale(1.12, 1.35);
    }
  }
  .drop > span,
  .drop small {
    position: relative;
  }
  .drop > span {
    font-size: 20px;
    font-weight: 770;
    letter-spacing: -0.01em;
  }
  .drop small {
    color: var(--dim);
    font-size: 13px;
    font-weight: 600;
  }
  .tension > span,
  .tension small,
  .hit > span,
  .hit small {
    color: var(--ink);
  }
  /* Tension, drop, landing. */
  .drop em {
    position: absolute;
    inset: auto 27% 7px;
    display: grid;
    grid-template-columns: 1.6fr 0.5fr 1fr;
    gap: 3px;
    opacity: 0;
    transition: opacity 0.2s;
  }
  .drop:not(.rest) em {
    opacity: 1;
  }
  .drop em b {
    --mark: var(--ink);
    height: 4px;
    border-radius: 4px;
    background: linear-gradient(90deg, var(--mark) calc(var(--done, 0) * 100%), color-mix(in srgb, var(--mark) 26%, transparent) calc(var(--done, 0) * 100%));
  }
  .landing em b {
    --mark: var(--text);
  }
  .tension em b:first-child {
    --done: var(--at);
  }
  .hit em b:nth-child(-n + 2),
  .landing em b:nth-child(-n + 2) {
    --done: 1;
  }
  .landing em b:last-child {
    --done: var(--back);
  }
  .tension {
    animation: shake 0.09s linear infinite alternate;
  }
  @keyframes shake {
    from {
      transform: translateX(calc(var(--at) * -1.6px));
    }
    to {
      transform: translateX(calc(var(--at) * 1.6px));
    }
  }
  /* Every song at once. The strands of all decks run through it. */
  .all {
    position: relative;
    display: grid;
    align-items: center;
    flex: none;
    height: clamp(60px, 7.9vh, 112px);
    border-radius: 18px;
    background: var(--pane);
    overflow: hidden;
    transition: transform 0.16s var(--ease);
  }
  .all:hover {
    transform: scale(1.015);
  }
  .all:active {
    transform: scale(0.97);
  }
  .all svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .all path {
    fill: none;
    stroke-width: 5.5;
    vector-effect: non-scaling-stroke;
    stroke-linecap: round;
    transform: translateX(calc(var(--turn) * 15px));
    transition: transform 0.9s var(--ease);
  }
  .all:hover path,
  .all:focus-visible path {
    animation: run 1.8s linear infinite;
  }
  @keyframes run {
    from {
      transform: translateX(calc(var(--turn) * 15px));
    }
    to {
      transform: translateX(calc(var(--turn) * 15px - 60px));
    }
  }
  .all > span {
    position: relative;
    display: grid;
    align-content: center;
    justify-self: center;
    max-width: calc(100% - 20px);
    height: 100%;
    padding: 0 16px;
    background: var(--pane);
    text-align: center;
  }
  .all strong,
  .all small {
    display: block;
  }
  .all strong {
    font-size: 16px;
    font-weight: 740;
    line-height: 19px;
  }
  .all small {
    font-size: 12.5px;
    font-weight: 560;
    line-height: 15px;
    opacity: 0.75;
  }
  button:disabled {
    opacity: 0.4;
    pointer-events: none;
  }

  .full {
    gap: 8px;
  }
  .full .big {
    flex: none;
    flex-direction: row;
    gap: 6px;
    height: 66px;
  }
  .full .go {
    min-height: 0;
    border-radius: 18px 5px 5px 18px;
  }
  .full .go > span {
    font-size: 22px;
    line-height: 23px;
  }
  .full .go small {
    padding: 0 5px;
    font-size: 12px;
    gap: 4px;
  }
  .full .side {
    width: 26px;
    border-radius: 5px 16px 16px 5px;
  }
  .full .mix {
    flex: 1.5;
  }
  .full .dropper {
    flex: 1.15;
    height: auto;
  }
  .full .drop {
    flex-direction: column;
    gap: 0;
    padding: 0 4px 6px;
    line-height: 19px;
  }
  .full .drop > span {
    font-size: 17px;
  }
  .full .drop small {
    font-size: 12px;
    line-height: 13px;
    text-align: center;
  }
  .full .drop em {
    inset-inline: 10px;
    bottom: 6px;
  }
  .full .all {
    flex: 0.95;
    min-width: 0;
    height: auto;
    border-radius: 16px;
  }
  /* The strands above the words, where there is no room beside them. */
  .full .all svg {
    bottom: auto;
    height: 27px;
  }
  .full .all path {
    stroke-width: 4;
  }
  .full .all > span {
    align-self: end;
    max-width: 100%;
    height: auto;
    padding: 0 4px 6px;
    background: none;
  }
  .full .all strong {
    font-size: 12.5px;
    line-height: 14px;
  }
  .full .all small {
    display: none;
  }
  .full .next {
    top: 6px;
    left: 7px;
    gap: 3px;
  }
  .full .next button {
    width: 20px;
    height: 17px;
    border-radius: 6px;
    font-size: 11.5px;
  }
  .full.slim .big {
    height: 74px;
  }
  .full.slim .go:has(~ .next) {
    padding-top: 22px;
    gap: 0;
  }
  .full.slim .go > span {
    font-size: 19px;
    line-height: 19px;
  }
  .slim.full .channel {
    gap: 3px;
    padding: 7px 5px 6px;
    border-radius: 14px;
  }
  .slim.full .volume {
    width: 25px;
    border-radius: 9px;
  }
  /* The names stand in the middle, once for all four. */
  .slim.full .channels {
    grid-template-columns: repeat(2, minmax(0, 1fr)) auto repeat(2, minmax(0, 1fr));
    gap: 5px;
  }
  .names {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 7px 0 6px;
    color: var(--dim);
    font-size: 11.5px;
    font-weight: 600;
    text-align: center;
  }
  .names span {
    display: grid;
    place-items: center;
    height: 32px;
  }
  @media (min-width: 1061px) {
    .slim .knobs :global(small),
    .slim .knobs :global(.knob > button) {
      display: none;
    }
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
  }
  .go kbd {
    top: -11px;
  }
  .all kbd {
    top: 5px;
    right: 6px;
  }
  /* Below the decks instead of between them. */
  @media (max-width: 1060px) {
    .center:not(.full) {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.25fr);
      align-items: stretch;
    }
    .center:not(.full) .cross {
      align-self: start;
    }
    .center:not(.full) .big {
      display: contents;
    }
    .center:not(.full) .mix {
      grid-area: 1 / 2;
    }
    .center:not(.full) :global(.weave) {
      grid-area: 1 / 2 / span 2;
    }
    .center:not(.full) .all {
      grid-area: 2 / 1;
      height: 56px;
    }
    .center:not(.full) .dropper {
      grid-area: 2 / 2;
    }
    .center:not(.full) .big:has(:global(.weave)) .dropper {
      grid-area: 2 / 1;
    }
    .center:not(.full) .go {
      min-height: 60px;
    }
    .center:not(.full) {
      grid-template-rows: auto auto;
    }
    .channel {
      height: 76px;
    }
    .slim.full .channels {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .slim.full .channel:nth-child(2) {
      order: 1;
    }
    .slim.full .channel:last-child {
      order: 2;
    }
    .names {
      display: none;
    }
    .knobs {
      flex-direction: row;
      align-items: center;
      justify-content: space-evenly;
    }
  }
</style>
