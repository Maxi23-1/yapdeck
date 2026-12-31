<script module lang="ts">
  import type { IconName } from "../components/Icon.svelte";

  export type Drawer = "cues" | "parts" | "effects" | "looks" | "pitch" | "tricks";
  export const ICONS: Record<Drawer, IconName> = { cues: "flag", parts: "people", effects: "wand", looks: "palette", pitch: "note", tricks: "disc" };
</script>

<script lang="ts">
  // The drawer of a deck: one row, with whatever was opened in it. Everything is heard at once.
  import Icon from "../components/Icon.svelte";
  import Slider from "../components/Slider.svelte";
  import { call } from "../lib/bridge";
  import { clock, maybe, number, t, type Key } from "../lib/i18n.svelte";
  import { app, attempt } from "../lib/state.svelte";
  import { EFFECTS, PARTS, type EffectName, type Side } from "./api";
  import { COLORS, act, decks } from "./decks.svelte";
  import { Held, untilUp } from "./held.svelte";
  import { deckHint } from "./keys.svelte";
  import Knob from "./Knob.svelte";
  import { isOn, placeOf, setPart, slides, soloPart, togglePart } from "./loud";
  import { looksFor } from "./looks";
  import { splitSong, stems } from "./split.svelte";

  let { side, open, slim = false, onmore }: { side: Side; open: Drawer; slim?: boolean; onmore: () => void } = $props();

  const deck = $derived(decks.state.decks[side]);
  /** While all songs play as one, each gives only some of its parts. */
  const weave = $derived(deck.playing ? decks.state.weave : null);
  const splitting = $derived(deck.track ? stems.busy[deck.track] : undefined);
  const looks = $derived(looksFor(app.clipPresets));

  // svelte-ignore state_referenced_locally
  const sliders = PARTS.map((_, part) => slides((volume) => setPart(side, part, volume)));

  let amount = $state(0.55);
  const pitch = new Held();

  const effect = (name: EffectName, on: boolean) => act({ do: "effect", deck: side, effect: name, on, amount });
  /** A tap switches it, and a longer press lets it go again. */
  function hold(name: EffectName, was: boolean) {
    const since = performance.now();
    effect(name, true);
    untilUp(() => (performance.now() - since > 260 || was) && effect(name, false));
  }
  function setAmount(value: number) {
    amount = value;
    EFFECTS.forEach((name, at) => deck.effects[at][0] && act({ do: "effect", deck: side, effect: name, on: null, amount: value }));
  }

  const wear = (look: string) => attempt(call("dj_look", { deck: side, look: deck.look === look ? null : look }));

  function roll(beats: number) {
    act({ do: "roll", deck: side, beats });
    untilUp(() => act({ do: "roll", deck: side, beats: null }));
  }
  function trick(name: "reverse" | "scratch") {
    act({ do: name, deck: side, on: true });
    untilUp(() => act({ do: name, deck: side, on: false }));
  }
  const beatsName = (beats: number) => (beats >= 1 ? number(beats) : `1/${number(1 / beats)}`);
  const resize = (times: number) => act({ do: "loopSize", deck: side, beats: Math.min(64, Math.max(1 / 32, deck.loopBeats * times)) });

  function sideways(event: WheelEvent) {
    const node = event.currentTarget as HTMLElement;
    if (node.scrollWidth <= node.clientWidth || event.deltaX) return;
    event.preventDefault();
    node.scrollBy({ left: event.deltaY });
  }
</script>

{#snippet cap(key: string)}{#if key}<kbd>{key}</kbd>{/if}{/snippet}

<div class={["rack", open, { slim }]} style:--color={COLORS[side]} onwheel={open === "effects" || open === "tricks" ? sideways : undefined}>
  {#if open === "parts" && deck.split}
    {#each PARTS as part, at (part)}
      {const volume = $derived(deck.parts[at])}
      {const on = $derived(isOn(volume) && (!weave || weave.parts[at] === side))}
      {const name = $derived(t(`dj.stem.${part}` as Key))}
      {const percent = $derived(`${number(volume * 100)}%`)}
      <div class={["part", { on }]}>
        <button aria-pressed={on} title={t("dj.partAbout")} onclick={() => (on || !isOn(volume)) && togglePart(side, at)} ondblclick={() => soloPart(side, at)}>
          <span class="clip">{name}</span>{#if volume !== 1 && isOn(volume)}<small class="num">{number(volume * 100)}</small>{/if}{#if at === 0}{@render cap(deckHint("voice", side))}{/if}
        </button>
        <span class="loud" dir="ltr" style:--at={placeOf(volume)} title="{t('dj.volume')}: {name}  ·  {percent}">
          <b></b><input {...sliders[at]} value={placeOf(volume)} aria-label="{t('dj.volume')}: {name}" aria-valuetext={percent} />
        </span>
      </div>
    {/each}
  {:else if open === "parts"}
    <button class={["split", { busy: splitting !== undefined }]} disabled={!deck.track || splitting !== undefined} onclick={() => deck.track && splitSong(deck.track)}>
      {#if splitting !== undefined}<i style:width="{splitting * 100}%"></i>{/if}
      <Icon name="scissors" size={16} /><span class="clip">{splitting !== undefined ? t("dj.splitting", { percent: number(splitting * 100) }) : t("dj.split")}</span>
    </button>
  {:else if open === "effects"}
    {#each EFFECTS as name, at (name)}
      {const on = $derived(deck.effects[at][0])}
      <button class="pad" disabled={!deck.track} aria-pressed={on} title={t("dj.effectAbout")} onpointerdown={(event) => event.button === 0 && hold(name, on)} onkeydown={(event) => (event.key === "Enter" || event.key === " ") && !event.repeat && effect(name, !on)}>
        <span class="clip">{t(`dj.effect.${name}` as Key)}</span>{#if name === "echo"}{@render cap(deckHint("echo", side))}{/if}
      </button>
    {/each}
    <Knob value={amount} rest={0.55} size={34} color="var(--color)" label={t("dj.amount")} onsend={setAmount} />
  {:else if open === "looks"}
    <div class="scroll" onwheel={sideways}>
      {#each looks as { id, name, about } (id)}
        <button class="pad" disabled={!deck.track} aria-pressed={deck.look === id} title={about} onclick={() => wear(id)}>{maybe(`clip.${id}`, name)}</button>
      {/each}
    </div>
    <button class="pad more" disabled={!deck.track} aria-pressed={deck.chain} title={t("dj.moreEffectsAbout")} onclick={onmore}><Icon name="sliders" size={16} />{#if !slim}{t("dj.moreEffects")}{/if}</button>
  {:else if open === "pitch"}
    {const key = $derived(pitch.over(deck.semitones))}
    <div class="slide">
      <span class="name"><span class="clip">{t("editor.pitch")}</span><button class="num" disabled={!key} title={t("dj.toNormal")} onclick={() => (pitch.set(0), act({ do: "pitch", deck: side, semitones: 0 }))}>{key > 0 ? "+" : ""}{number(key, 1)}</button></span>
      <Slider value={key} min={-12} max={12} step={1} reset={0} label={t("editor.pitch")} text={number(key)} oninput={(semitones) => (pitch.set(semitones), act({ do: "pitch", deck: side, semitones }))} />
    </div>
    <button class="pad lock" disabled={!deck.track} aria-pressed={!deck.lock} title={t("dj.vinylAbout")} onclick={() => act({ do: "lock", deck: side, on: !deck.lock })}>{t("dj.vinyl")}</button>
  {:else if open === "tricks"}
    <button class="pad" disabled={!deck.playing} title={t("dj.brakeAbout")} onclick={() => act({ do: "brake", deck: side })}>{t("dj.style.brake")}{@render cap(deckHint("brake", side))}</button>
    <button class="pad" disabled={!deck.playing} title={t("dj.spinAbout")} onclick={() => act({ do: "spin", deck: side })}>{t("dj.style.spin")}{@render cap(deckHint("spin", side))}</button>
    {#each ["reverse", "scratch"] as const as name (name)}
      <button class="pad" disabled={!deck.playing} title={t(`dj.${name}About`)} onpointerdown={(event) => event.button === 0 && trick(name)}>{t(`dj.${name}`)}{@render cap(deckHint(name, side))}</button>
    {/each}
    <div class="joined">
      {#each [1, 0.5, 0.25] as beats (beats)}
        <button class="pad num" disabled={!deck.track} aria-label="{t('dj.rollShort')} {beatsName(beats)}" title={t("dj.roll")} onpointerdown={() => roll(beats)}>{beats === 1 ? `${t("dj.rollShort")} ` : ""}{beatsName(beats)}{#if beats === 0.5}{@render cap(deckHint("roll", side))}{/if}</button>
      {/each}
    </div>
  {:else if open === "cues"}
    {#if slim}
      <button class="pad" disabled={!deck.track} title={t("dj.cueAbout")} onpointerdown={() => {
        act({ do: "cue", deck: side, down: true });
        untilUp(() => act({ do: "cue", deck: side, down: false }));
      }}><span class="clip">{t("dj.cue")}</span>{@render cap(deckHint("cue", side))}</button>
    {/if}
    {#each { length: slim ? 4 : 0 } as _, index (index)}
      {const cue = $derived(deck.cues[index])}
      <button
        class={["pad num hot", { set: cue !== null }]}
        disabled={!deck.track}
        aria-label="{cue === null ? t('dj.setCue') : clock(cue)} {index + 1}"
        title={cue === null ? t("dj.setCue") : `${clock(cue)}  ·  ${t("dj.clearCue")}`}
        onclick={() => act({ do: "hot", deck: side, index })}
        oncontextmenu={(event) => (event.preventDefault(), act({ do: "clearHot", deck: side, index }))}
      >{index + 1}{@render cap(deckHint("hot", side, String(index)))}</button>
    {/each}
    <button class="pad" disabled={!deck.track} aria-label={t("dj.back4")} title={t("dj.back4")} onclick={() => act({ do: "skip", deck: side, beats: -4 })}><Icon name="back" size={16} />{#if !slim}4{/if}</button>
    <div class="joined">
      <button class="pad" disabled={!deck.track} aria-label={t("dj.shorter")} title={t("dj.shorter")} onclick={() => resize(0.5)}>½</button>
      <button class="pad grow num" disabled={!deck.track} aria-pressed={!!deck.looped} title={t("dj.loop")} onclick={() => act({ do: "loop", deck: side, beats: deck.looped ? null : deck.loopBeats })}><Icon name="loop" size={16} />{beatsName(deck.loopBeats)}{@render cap(deckHint("loop", side))}</button>
      <button class="pad" disabled={!deck.track} aria-label={t("dj.longer")} title={t("dj.longer")} onclick={() => resize(2)}>2×</button>
    </div>
    <button class="pad ahead" disabled={!deck.track} aria-label={t("dj.ahead4")} title={t("dj.ahead4")} onclick={() => act({ do: "skip", deck: side, beats: 4 })}>{#if !slim}4{/if}<Icon name="back" size={16} /></button>
  {/if}
</div>

<style>
  .rack {
    --tall: clamp(40px, 4.6vh, 58px);
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
    height: var(--tall);
    min-width: 0;
  }
  .slim {
    --tall: clamp(34px, 3.8vh, 50px);
    gap: 4px;
  }
  /* Long words push the last ones out of sight, where they can be scrolled to. */
  .effects,
  .tricks {
    overflow-x: auto;
    scrollbar-width: none;
  }
  .pad {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 1 1 auto;
    gap: 5px;
    min-width: 0;
    height: 100%;
    padding: 0 8px;
    border-radius: 11px;
    background: var(--raised);
    font-size: 13px;
    font-weight: 620;
    white-space: nowrap;
    transition: background 0.12s, transform 0.12s var(--ease);
  }
  .slim .pad {
    padding: 0 6px;
    border-radius: 9px;
    font-size: 12.5px;
  }
  .effects .pad,
  .tricks .pad {
    flex-shrink: 0;
    padding: 0 6px;
  }
  .pad:hover {
    background: var(--hover);
  }
  .pad:active {
    transform: scale(0.96);
  }
  .pad:active,
  .pad[aria-pressed="true"] {
    background: var(--color);
    color: var(--ink);
  }
  button:disabled {
    opacity: 0.4;
    pointer-events: none;
  }
  /* A switch, and below it how loud the part is. */
  .parts:has(.part) {
    height: auto;
  }
  .part {
    display: grid;
    flex: 1 1 0;
    gap: 3px;
    min-width: 0;
    padding: 3px 3px 2px;
    border-radius: 13px;
    background: var(--raised);
  }
  .part button {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-width: 0;
    height: calc(var(--tall) - 13px);
    padding: 0 3px;
    border-radius: 10px;
    background: var(--hover);
    color: var(--faint);
    font-weight: 660;
    transition: background 0.14s, color 0.14s, transform 0.12s var(--ease);
  }
  .part small {
    font-size: 11.5px;
    font-weight: 700;
    opacity: 0.8;
  }
  .part.on button {
    background: color-mix(in srgb, var(--color) 82%, var(--pane));
    color: var(--ink);
  }
  .part button:active {
    transform: scale(0.96);
  }
  .loud {
    position: relative;
    height: 20px;
    margin: 0 4px;
  }
  .loud::before,
  .loud b {
    content: "";
    position: absolute;
    inset: 7px 0;
    border-radius: 6px;
    background: var(--hover);
  }
  .loud b {
    clip-path: inset(0 calc((1 - var(--at)) * 100%) 0 0 round 6px);
    background: var(--faint);
  }
  .on .loud b {
    background: var(--color);
  }
  /* 100% is in the middle. */
  .loud::after {
    content: "";
    position: absolute;
    inset: 4px calc(50% - 1px);
    border-radius: 2px;
    background: var(--faint);
    pointer-events: none;
  }
  .loud input {
    position: relative;
    z-index: 1;
    display: block;
    width: 100%;
    height: 20px;
    margin: 0;
    background: none;
    -webkit-appearance: none;
    appearance: none;
  }
  .loud input::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 9px;
    height: 16px;
    border-radius: 5px;
    background: var(--solid);
  }
  .slim .part {
    gap: 1px;
    padding: 2px 2px 0;
    border-radius: 10px;
  }
  .slim .part button {
    height: calc(var(--tall) - 11px);
    border-radius: 8px;
    font-size: 13px;
  }
  .split {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 1;
    gap: 9px;
    min-width: 0;
    height: 100%;
    padding: 0 12px;
    border-radius: 12px;
    background: var(--raised);
    color: var(--dim);
    font-weight: 600;
    overflow: hidden;
  }
  .slim .split {
    border-radius: 9px;
    font-size: 13px;
  }
  .split:hover {
    background: var(--hover);
    color: var(--text);
  }
  .split.busy {
    opacity: 1;
  }
  .split i {
    position: absolute;
    inset: 0 auto 0 0;
    background: color-mix(in srgb, var(--color) 34%, transparent);
    transition: width 0.4s;
  }
  .split span,
  .split :global(svg) {
    position: relative;
  }
  .scroll {
    display: flex;
    flex: 1;
    gap: inherit;
    min-width: 0;
    height: 100%;
    border-radius: 11px;
    overflow-x: auto;
    scrollbar-width: none;
    mask-image: linear-gradient(90deg, #000 calc(100% - 22px), transparent);
  }
  .scroll::-webkit-scrollbar {
    display: none;
  }
  .scroll::after {
    content: "";
    flex: none;
    width: 14px;
  }
  .scroll .pad {
    flex: none;
    padding: 0 12px;
  }
  .more {
    flex: none;
    padding: 0 12px;
  }
  .slim .more {
    padding: 0 9px;
  }
  .slide {
    --tone: var(--color);
    flex: 1.4;
    min-width: 0;
    padding: 0 3px;
  }
  .slide .name {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px;
    height: 17px;
    font-size: 12.5px;
    font-weight: 600;
    line-height: 17px;
    color: var(--dim);
  }
  .slim .slide .name {
    height: 14px;
    font-size: 12px;
    line-height: 14px;
  }
  .slim .slide :global(input) {
    height: 20px;
  }
  .slide button {
    border-radius: 5px;
    color: var(--text);
    font-weight: 700;
  }
  .slide button:disabled {
    opacity: 1;
    color: var(--faint);
  }
  .slide button:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .lock {
    flex: 0 1 auto;
    margin-inline-start: 5px;
  }
  .hot {
    flex: 1 1 24px;
    color: var(--faint);
  }
  .hot.set {
    background: color-mix(in srgb, var(--color) 82%, var(--pane));
    color: var(--ink);
  }
  .joined {
    display: flex;
    flex: 3 1 auto;
    gap: 2px;
    height: 100%;
  }
  .joined .pad:not(:last-child) {
    border-top-right-radius: 3px;
    border-bottom-right-radius: 3px;
  }
  .joined .pad:not(:first-child) {
    border-top-left-radius: 3px;
    border-bottom-left-radius: 3px;
  }
  .ahead :global(svg) {
    transform: scaleX(-1);
  }
  kbd {
    position: absolute;
    top: 0;
    right: 0;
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
  /* Decks this narrow are on a page that scrolls, so there is room for a second row. */
  @container deck (max-width: 372px) {
    .rack:not(.slim):is(.effects, .tricks) {
      flex-wrap: wrap;
      height: auto;
      overflow: visible;
    }
    .rack:not(.slim):is(.effects, .tricks) .pad {
      flex-basis: 22%;
      height: var(--tall);
    }
    .rack.tricks:not(.slim) .pad {
      flex-basis: 30%;
    }
  }
</style>
