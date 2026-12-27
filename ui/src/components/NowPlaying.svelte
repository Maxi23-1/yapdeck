<script lang="ts">
  // Everything that is playing, one row each, over the bar at the bottom.
  import type { Playing } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, t } from "../lib/i18n.svelte";
  import { app, attempt, playingTitle, soundColor } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const color = (item: Playing) => {
    const sound = app.byId.get(item.sound);
    return sound ? soundColor(sound) : "var(--accent)";
  };

  function seek(event: MouseEvent, item: Playing) {
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    let part = (event.clientX - box.left) / box.width;
    if (document.documentElement.dir === "rtl") part = 1 - part;
    call("seek", { id: item.id, seconds: part * item.duration }).catch(() => {});
  }
  const pauseAll = (paused: boolean) => app.playing.forEach((item) => attempt(call("pause", { id: item.id, paused })));
  const allPaused = $derived(app.playing.every((item) => item.paused));

  function outside(node: HTMLElement) {
    const away = (event: PointerEvent) => {
      const target = event.target as HTMLElement;
      if (!node.contains(target) && !target.closest("[data-now]")) onclose();
    };
    addEventListener("pointerdown", away, true);
    return () => removeEventListener("pointerdown", away, true);
  }
</script>

<svelte:window onkeydown={(event) => event.key === "Escape" && onclose()} />

<div class="panel" role="dialog" aria-label={t("dock.playing")} {@attach outside}>
  <header>
    <strong class="grow">{t("dock.playing")}</strong>
    <button class="btn small bare" onclick={() => pauseAll(!allPaused)}><Icon name={allPaused ? "play" : "pause"} size={15} />{allPaused ? t("dock.resumeAll") : t("dock.pauseAll")}</button>
    <button class="btn small bare" onclick={() => attempt(call("stop_all"))}><Icon name="stop" size={15} />{t("dock.stopAll")}</button>
  </header>
  <div class="rows">
    {#each app.playing.toReversed() as item (item.id)}
      <div class={["row", { paused: item.paused }]} style:--color={color(item)}>
        <i>{app.byId.get(item.sound)?.emoji ?? ""}</i>
        <div class="grow">
          <div class="line">
            <strong class="clip" dir="auto">{playingTitle(item)}</strong>
            <span class="num dim">{clock(item.position)} / {clock(item.duration)}</span>
          </div>
          <button class="track" aria-label="{t('action.seek')}: {playingTitle(item)}" onclick={(event) => seek(event, item)}><span style:width="{Math.min(1, item.position / Math.max(0.05, item.duration)) * 100}%"></span></button>
        </div>
        <button class="btn icon small" aria-label="{item.paused ? t('action.resume') : t('action.pause')}: {playingTitle(item)}" onclick={() => attempt(call("pause", { id: item.id, paused: !item.paused }))}><Icon name={item.paused ? "play" : "pause"} size={17} /></button>
        <button class="btn icon small" aria-label="{t('action.stop')}: {playingTitle(item)}" onclick={() => attempt(call("stop", { id: item.id }))}><Icon name="stop" size={17} /></button>
      </div>
    {/each}
  </div>
</div>

<style>
  .panel {
    position: absolute;
    inset-inline: 0;
    bottom: calc(100% + 12px);
    z-index: 20;
    display: flex;
    flex-direction: column;
    max-height: min(420px, 60vh);
    border-radius: 20px;
    background: var(--raised);
    box-shadow: var(--shadow);
    animation: rise 0.18s var(--ease);
  }
  header {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 10px 10px 4px 18px;
  }
  header .btn:hover {
    background: var(--hover);
  }
  .rows {
    overflow-y: auto;
    padding: 2px 10px 10px;
  }
  .row {
    gap: 8px;
    padding: 7px 8px;
    border-radius: 13px;
  }
  .row .grow {
    margin-inline: 4px 6px;
  }
  .row .btn {
    background: var(--hover);
  }
  .row .btn:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  i {
    display: grid;
    place-items: center;
    flex: none;
    width: 34px;
    height: 34px;
    border-radius: 11px;
    background: var(--color);
    font-style: normal;
    font-size: 19px;
  }
  .paused i,
  .paused .grow {
    opacity: 0.55;
  }
  .line {
    display: flex;
    gap: 10px;
    font-size: 13.5px;
  }
  .line strong {
    flex: 1;
    min-width: 0;
  }
  .line span {
    flex: none;
    font-size: 12.5px;
  }
  .track {
    display: block;
    width: 100%;
    height: 12px;
    padding: 4px 0;
  }
  .track {
    background: linear-gradient(var(--hover), var(--hover)) center / 100% 4px no-repeat;
  }
  .track span {
    display: block;
    height: 4px;
    border-radius: 4px;
    background: var(--color);
  }
</style>
