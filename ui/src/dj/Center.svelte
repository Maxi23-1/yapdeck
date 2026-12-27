<script lang="ts">
  // The mixer between the decks, and the button that does it all.
  import Icon from "../components/Icon.svelte";
  import { number, t, type Key } from "../lib/i18n.svelte";
  import { openMenu } from "../lib/menu.svelte";
  import { STYLES, type Side } from "./api";
  import { COLORS, LETTERS, SIDES, act, decks } from "./decks.svelte";
  import { hint } from "./keys.svelte";
  import Knob from "./Knob.svelte";

  const state = $derived(decks.state);
  const blend = $derived(state.blend);
  const other = $derived<Side>(decks.front === 0 ? 1 : 0);
  const canMix = $derived(!!blend || (!!state.decks[other].track && (decks.playing || !!state.decks[decks.front].track)));
  const share = (side: Side) => (side ? Math.sin((state.fader * Math.PI) / 2) : Math.cos((state.fader * Math.PI) / 2));

  const styleMenu = () => [
    { label: t("dj.style.auto"), note: t("dj.style.autoNote"), checked: decks.style === null, run: () => (decks.style = null) },
    ...STYLES.map((style, at) => ({ label: t(`dj.style.${style}` as Key), note: t(`dj.styleNote.${style}` as Key), divided: !at, checked: decks.style === style, run: () => (decks.style = style) })),
  ];

  const status = $derived.by(() => {
    if (!blend) return decks.style ? t(`dj.style.${decks.style}` as Key) : t("dj.style.auto");
    if (blend.wait > 0) return t("dj.mixIn", { count: number(Math.ceil(blend.wait)) });
    return t(`dj.style.${blend.style}` as Key);
  });

  const kill = (deck: Side, band: number) => act({ do: "band", deck, band, value: state.decks[deck].bands[band] > 0.02 ? 0 : 1 });
  const db = (value: number) => (value < 0.01 ? "−∞" : `${value >= 1 ? "+" : "−"}${number(Math.abs(20 * Math.log10(value)), 1)} dB`);
  const BANDS: [number, Key][] = [[2, "dj.high"], [1, "dj.mid"], [0, "dj.low"]];
</script>

<section class={["center", { full: decks.full }]} aria-label={t("tab.mixer")}>
  {#if decks.full}
    <div class="channels">
      {#each SIDES as side (side)}
        {const deck = $derived(state.decks[side])}
        <div class={["channel", { flip: side === 1 }]} style:--color={COLORS[side]}>
          <div class="knobs">
            {#each BANDS as [band, name] (band)}
              <Knob value={deck.bands[band]} max={2} rest={1} size={36} color="var(--color)" label="{t(name)} {LETTERS[side]}" name={t(name)} text={db} killed={deck.bands[band] < 0.02} onsend={(value) => act({ do: "band", deck: side, band, value })} onkill={() => kill(side, band)} />
            {/each}
            <Knob value={deck.sweep} min={-1} max={1} size={36} color="var(--color)" label="{t('dj.filter')} {LETTERS[side]}" name={t("dj.filter")} text={(value) => (value ? `${value > 0 ? "↑" : "↓"} ${number(Math.abs(value) * 100)}%` : t("dj.off"))} onsend={(value) => act({ do: "sweep", deck: side, value })} />
          </div>
          <label class="volume">
            <i class="level" style:transform="scaleY({Math.min(1, Math.sqrt(deck.level))})"></i>
            <i class="handle" style:bottom="calc({deck.volume * 100}% - {deck.volume * 22}px)"><b>{LETTERS[side]}</b></i>
            <input type="range" min="0" max="1" step="0.01" value={deck.volume} aria-label="{t('dj.volume')} {LETTERS[side]}" oninput={(event) => act({ do: "volume", deck: side, value: event.currentTarget.valueAsNumber })} ondblclick={() => act({ do: "volume", deck: side, value: 1 })} />
          </label>
        </div>
      {/each}
    </div>
  {/if}

  <div class="cross" dir="ltr" style:--a={COLORS[0]} style:--b={COLORS[1]} style:--at={state.fader}>
    <button aria-label={t("dj.onlyDeck", { deck: LETTERS[0] })} title={t("dj.onlyDeck", { deck: LETTERS[0] })} style:background={COLORS[0]} style:opacity={0.35 + 0.65 * share(0)} onclick={() => act({ do: "fader", value: 0 })}>A</button>
    <label>
      <i class="rail"></i>
      <i class="grip"></i>
      <input type="range" min="0" max="1" step="0.005" value={state.fader} aria-label={t("dj.fader")} oninput={(event) => act({ do: "fader", value: event.currentTarget.valueAsNumber })} ondblclick={() => act({ do: "fader", value: 0.5 })} />
    </label>
    <button aria-label={t("dj.onlyDeck", { deck: LETTERS[1] })} title={t("dj.onlyDeck", { deck: LETTERS[1] })} style:background={COLORS[1]} style:opacity={0.35 + 0.65 * share(1)} onclick={() => act({ do: "fader", value: 1 })}>B</button>
  </div>

  <div class="big">
  <div class="mix" data-tour="dj.mix">
    <button
      class={["go", { going: blend && blend.wait <= 0, waiting: blend && blend.wait > 0 }]}
      disabled={!canMix}
      style:--from={COLORS[blend?.from ?? decks.front]}
      style:--to={COLORS[blend ? (blend.from === 0 ? 1 : 0) : other]}
      style:--at={blend?.at ?? 0}
      title={t("dj.mixAbout")}
      onclick={() => act({ do: "mix", style: decks.style, beats: null })}
    >
      <span>{t("dj.mix")}</span>
      <small>{status}</small>
      {#if hint("mix")}<kbd>{hint("mix")}</kbd>{/if}
    </button>
    {#if blend}
      <button class="side" aria-label={t("action.cancel")} title={t("action.cancel")} onclick={() => act({ do: "cancelMix" })}><Icon name="close" size={20} /></button>
    {:else}
      <button class="side" aria-haspopup="menu" aria-label={t("dj.styles")} title={t("dj.styles")} onclick={(event) => openMenu(event, styleMenu)}><Icon name="chevron" size={20} /></button>
    {/if}
  </div>

  <button
    data-tour="dj.drop"
    class={["drop", { held: state.tension !== null }]}
    disabled={!decks.playing || !!blend}
    style:--at={state.tension ?? 0}
    title={t("dj.dropAbout")}
    onpointerdown={() => {
      act({ do: "drop", down: true });
      addEventListener("pointerup", () => act({ do: "drop", down: false }), { once: true });
    }}
    onkeydown={(event) => event.key === "Enter" && !event.repeat && act({ do: "drop", down: true })}
    onkeyup={(event) => event.key === "Enter" && act({ do: "drop", down: false })}
  >
    <i></i><span>{t("dj.drop")}</span><small>{state.tension !== null ? t("dj.dropLetGo") : t("dj.dropHold")}</small>
    {#if hint("drop")}<kbd>{hint("drop")}</kbd>{/if}
  </button>
  </div>
</section>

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
  .cross button {
    flex: none;
    width: 36px;
    height: 36px;
    border-radius: 11px;
    color: var(--ink);
    font-weight: 760;
    text-align: center;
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
    gap: 10px;
    min-height: 152px;
  }
  .full .big {
    flex: none;
    flex-direction: row;
    gap: 8px;
    height: 62px;
    min-height: 0;
  }
  .mix {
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
    min-height: 88px;
    border-radius: 24px 6px 6px 24px;
    /* It fills with the colour of the song that comes in. */
    background: linear-gradient(90deg, var(--to) calc(var(--at) * 100%), var(--from) calc(var(--at) * 100%));
    color: var(--ink);
    transition: transform 0.12s var(--ease);
  }
  .go:active {
    transform: scale(0.98);
  }
  .go span {
    font-size: 30px;
    font-weight: 780;
    letter-spacing: -0.02em;
    line-height: 32px;
  }
  .go small {
    font-size: 13px;
    font-weight: 640;
  }
  .waiting span {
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
  }
  .side:hover {
    background: var(--hover);
  }
  .drop {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    height: 54px;
    border-radius: 18px;
    background: var(--raised);
    touch-action: none;
  }
  .drop:hover {
    background: var(--hover);
  }
  .drop i {
    position: absolute;
    inset: 0;
    border-radius: 18px;
    background: var(--accent);
    clip-path: inset(0 calc(50% - var(--at) * 50%) round 18px);
    opacity: 0;
  }
  .held i {
    opacity: 1;
  }
  .drop span,
  .drop small {
    position: relative;
  }
  .drop span {
    font-size: 19px;
    font-weight: 760;
  }
  .drop small {
    color: var(--dim);
    font-size: 13px;
    font-weight: 560;
  }
  .held {
    animation: shake 0.09s linear infinite alternate;
  }
  .held span,
  .held small {
    mix-blend-mode: normal;
    color: color-mix(in srgb, var(--ink) calc(var(--at) * 100%), var(--text));
  }
  @keyframes shake {
    from {
      transform: translateX(calc(var(--at) * -1.6px));
    }
    to {
      transform: translateX(calc(var(--at) * 1.6px));
    }
  }
  button:disabled {
    opacity: 0.4;
    pointer-events: none;
  }
  .full .go {
    min-height: 0;
    border-radius: 18px 5px 5px 18px;
  }
  .full .side {
    width: 34px;
    border-radius: 5px 18px 18px 5px;
  }
  .full .go span {
    font-size: 23px;
    line-height: 25px;
  }
  .full .drop {
    flex: 0 0 104px;
    flex-direction: column;
    gap: 0;
    height: auto;
    padding-inline: 8px;
    line-height: 20px;
  }
  .full .drop small {
    font-size: 12px;
    line-height: 13px;
    text-align: center;
  }
  .full {
    gap: 8px;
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
  /* Below both decks instead of between them. */
  @media (max-width: 1060px) {
    .center:not(.full) {
      flex-direction: row;
    }
    .center:not(.full) .cross {
      flex: 1;
    }
    .center:not(.full) .big {
      flex: 1.5;
      flex-direction: row;
      min-height: 0;
    }
    .center:not(.full) .go {
      min-height: 68px;
    }
    .center:not(.full) .drop {
      flex: 0 0 130px;
      flex-direction: column;
      gap: 0;
      height: auto;
      line-height: 20px;
    }
    .drop small {
      text-align: center;
    }
    .channel {
      height: 80px;
    }
    .knobs {
      flex-direction: row;
      justify-content: space-evenly;
    }
  }
</style>
