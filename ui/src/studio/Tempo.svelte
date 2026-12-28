<script lang="ts">
  // How fast the project goes: typed in, tapped, or taken from a sound. Beats and bars on the
  // timeline follow from it.
  import { number, t } from "../lib/i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { isStill } from "./frames";
  import { studio } from "./studio.svelte";
  import { FASTEST, SLOWEST, firstBar, tapped, tidyBpm } from "./tempo";

  const USUAL = 120;
  /** After a pause this long, taps are counted anew. */
  const PAUSE = 2000;

  let button = $state<HTMLElement | null>(null);
  let card = $state<HTMLElement | null>(null);
  let pad = $state<HTMLElement | null>(null);
  let open = $state(false);
  let taps = $state.raw<number[]>([]);
  const { tempo } = $derived(studio);

  const set = (bpm: number) => studio.setTempo({ bpm: Math.min(FASTEST, Math.max(SLOWEST, bpm)), start: tempo?.start ?? 0 });
  const step = (by: number) => set((tempo ? Math.round(tempo.bpm) : USUAL) + by);

  function typed(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const bpm = Number(input.value.replace(",", "."));
    if (input.value.trim() && Number.isFinite(bpm) && bpm > 0) set(tidyBpm(bpm));
    input.value = tempo ? number(tempo.bpm, 1) : "";
  }

  /** Also for the key. The first tap only opens the card. */
  export function tap() {
    if (!open) card?.showPopover();
    const now = performance.now();
    taps = [...(taps.length && now - taps.at(-1)! < PAUSE ? taps.slice(-11) : []), now];
    const bpm = tapped(taps);
    if (bpm) set(bpm);
    if (!isStill()) pad?.animate([{ scale: 0.94 }, { scale: 1 }], { duration: 200, easing: "ease-out" });
  }

  function place() {
    const box = button!.getBoundingClientRect();
    const width = card!.offsetWidth;
    card!.style.left = `${Math.min(innerWidth - width - 12, Math.max(12, box.left + box.width / 2 - width / 2))}px`;
    card!.style.top = `${box.bottom + 8}px`;
  }
</script>

<button bind:this={button} class={["chip", { on: tempo }]} title="{t('studio.tempo')} (T)" aria-label={t("studio.tempo")} aria-expanded={open} disabled={!studio.project} popovertarget="tempo">
  <Icon name="metronome" size={18} />{#if tempo}<b class="num">{number(tempo.bpm, 1)}</b>{/if}
</button>

<div id="tempo" class="card" popover="auto" bind:this={card} role="dialog" aria-label={t("studio.tempo")} ontoggle={(event) => ((open = event.newState === "open"), (taps = []), open && place())}>
  <div class="speed">
    <button class="round" aria-label={t("studio.slower")} title={t("studio.slower")} onclick={() => step(-1)}><Icon name="minus" size={18} /></button>
    <label>
      <input class="num" inputmode="decimal" value={tempo ? number(tempo.bpm, 1) : ""} placeholder={String(USUAL)} aria-label={t("studio.bpm")} onchange={typed} onkeydown={(event) => event.key === "Enter" && event.currentTarget.blur()} />
      <span>{t("studio.bpm")}</span>
    </label>
    <button class="round" aria-label={t("studio.faster")} title={t("studio.faster")} onclick={() => step(1)}><Icon name="plus" size={18} /></button>
  </div>
  <button class="tap" bind:this={pad} onpointerdown={(event) => event.button === 0 && (event.preventDefault(), tap())} onkeydown={(event) => (event.key === "Enter" || event.key === " ") && !event.repeat && (event.preventDefault(), event.stopPropagation(), tap())}>{t("studio.tap")}<small>{t("studio.tapAbout")}</small></button>
  <button class="btn" disabled={!studio.chosen.length || !!studio.busy} onclick={() => studio.takeTempo()}><Icon name="wave" size={17} />{t("studio.takeTempo")}</button>
  {#if tempo}
    {const start = $derived(firstBar(tempo.bpm, studio.cursor))}
    <button class="btn" disabled={Math.abs(start - tempo.start) < 1e-4} onclick={() => studio.setTempo({ ...tempo, start })}><Icon name="line" size={17} />{t("studio.barHere")}</button>
    <div class="switch"><span class="grow">{t("studio.showBeats")}</span><Toggle on={studio.grid} label={t("studio.showBeats")} onchange={(on) => (studio.grid = on)} /></div>
    <button class="none" onclick={() => studio.setTempo(null)}>{t("studio.noTempo")}</button>
  {/if}
</div>

<style>
  .chip {
    display: flex;
    align-items: center;
    gap: 5px;
    flex: none;
    height: 32px;
    padding: 0 7px;
    border-radius: 9px;
    color: var(--dim);
  }
  .chip:hover,
  .chip[aria-expanded="true"] {
    background: var(--raised);
    color: var(--text);
  }
  .chip:disabled {
    opacity: 0.42;
    pointer-events: none;
  }
  .on {
    color: var(--text);
  }
  b {
    font-size: 14px;
    font-weight: 660;
  }
  .card {
    position: fixed;
    inset: auto;
    width: 304px;
    margin: 0;
    padding: 16px;
    border: 0;
    border-radius: 20px;
    background: var(--raised);
    color: var(--text);
    box-shadow: var(--shadow);
  }
  .card:popover-open {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
    animation: rise 0.18s var(--ease);
  }
  .speed {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .round {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--hover);
  }
  .round:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  label {
    display: grid;
    justify-items: center;
  }
  input {
    width: 128px;
    border: 0;
    border-radius: 12px;
    outline: none;
    background: none;
    font-size: 38px;
    font-weight: 740;
    letter-spacing: -0.03em;
    line-height: 1.15;
    text-align: center;
    user-select: text;
  }
  input:hover,
  input:focus {
    background: var(--hover);
  }
  input::placeholder {
    color: var(--faint);
  }
  label span {
    font-size: 12px;
    font-weight: 600;
    color: var(--dim);
  }
  .tap {
    display: grid;
    place-content: center;
    gap: 1px;
    height: 74px;
    margin-top: 4px;
    border-radius: 16px;
    background: var(--accent);
    color: var(--ink);
    font-size: 17px;
    font-weight: 720;
    text-align: center;
  }
  .tap small {
    font-size: 12px;
    font-weight: 540;
  }
  .card .btn {
    justify-content: flex-start;
    background: var(--hover);
  }
  .card .btn:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .switch {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 4px 2px 0;
    font-size: 13.5px;
  }
  .none {
    padding: 6px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 580;
    text-align: center;
    color: var(--dim);
  }
  .none:hover {
    color: var(--text);
  }
</style>
