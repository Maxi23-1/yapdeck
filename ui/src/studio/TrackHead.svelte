<script lang="ts">
  import type { Track } from "../lib/api";
  import { number, t } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { PALETTE, paint } from "../lib/palette";
  import Icon from "../components/Icon.svelte";
  import Slider from "../components/Slider.svelte";
  import { studio } from "./studio.svelte";

  let { track, index, height }: { track: Track; index: number; height: number } = $props();

  let naming = $state(false);
  const name = $derived(track.name || t("studio.track", { number: index + 1 }));
  const volume = (value: number) => `${number(value * 100)}%`;
  const effects = $derived(track.effects.filter((effect) => effect.enabled).length);

  function adjust() {
    studio.track = track.id;
    studio.setRange(null);
    studio.scope = "track";
    studio.showPanel("adjust");
  }

  const items = (): MenuItem[] => [
    { label: t("studio.trackEffects"), icon: "wand", run: adjust },
    { label: t("action.rename"), icon: "pencil", run: () => (naming = true) },
    { label: t("sound.duplicate"), icon: "copy", run: () => studio.duplicateTrack(track.id) },
    {
      label: t("sound.color"),
      icon: "palette",
      items: PALETTE.map((dot, at) => ({ label: t("sound.colorNumber", { number: at + 1 }), dot, swatch: true, checked: track.color === at, run: () => studio.patchTrack(track.id, { color: at }) })),
    },
    ...(index > 0 ? [{ label: t("studio.moveUp"), icon: "sort" as const, divided: true, run: () => studio.moveTrack(track.id, -1) }] : []),
    ...(index < studio.tracks.length - 1 ? [{ label: t("studio.moveDown"), icon: "sort" as const, divided: index === 0, run: () => studio.moveTrack(track.id, 1) }] : []),
    { label: t("studio.removeTrack"), icon: "trash", danger: true, divided: true, run: () => studio.removeTrack(track.id) },
  ];

  function rename(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value.trim();
    if (naming && value !== track.name) studio.patchTrack(track.id, { name: value });
    naming = false;
  }
</script>

<div
  class={["head", { on: studio.track === track.id && studio.tracks.length > 1, tight: height < 100 }]}
  style:height="{height}px"
  style:--color={paint(track.color)}
  role="group"
  aria-label={name}
  onpointerdown={() => (studio.track = track.id)}
  oncontextmenu={(event) => openMenu(event, items, true)}
>
  <div class="line">
    <i></i>
    {#if naming}
      <!-- svelte-ignore a11y_autofocus -->
      <input value={track.name} placeholder={name} autofocus onblur={rename} onkeydown={(event) => (event.key === "Enter" ? event.currentTarget.blur() : event.key === "Escape" && (naming = false))} />
    {:else}
      <button class="name clip" title={t("action.rename")} ondblclick={() => (naming = true)} dir="auto">{name}</button>
    {/if}
    <button class="tool" aria-label={t("studio.trackOptions", { name })} onclick={(event) => openMenu(event, items)}><Icon name="more" size={16} /></button>
  </div>
  <div class="line">
    <button class={["tool", { off: track.muted }]} aria-pressed={track.muted} aria-label={t("studio.mute", { name })} title={t("studio.mute", { name })} onclick={() => studio.patchTrack(track.id, { muted: !track.muted })}>
      <Icon name={track.muted ? "speakerOff" : "speaker"} size={16} />
    </button>
    <button class={["tool", { solo: track.solo }]} aria-pressed={track.solo} aria-label={t("studio.solo", { name })} title={t("studio.solo", { name })} onclick={() => studio.patchTrack(track.id, { solo: !track.solo })}>
      <Icon name="headphones" size={16} />
    </button>
    <button class={["tool", { fx: effects }]} aria-label={t("studio.trackEffects")} title={t("studio.trackEffects")} onclick={adjust}><Icon name="wand" size={16} /></button>
  </div>
  <div class="line volume" title={volume(track.volume)}>
    <Slider
      label={t("studio.volumeOf", { name })}
      text={volume(track.volume)}
      value={track.volume}
      max={4}
      boost
      reset={1}
      oninput={(value) => studio.patchTrack(track.id, { volume: value }, false)}
      onchange={() => studio.settle()}
    />
  </div>
</div>

<style>
  .head {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 4px;
    flex: none;
    margin-inline-end: 6px;
    padding: 6px 8px 6px 10px;
    border-radius: 12px;
    background: var(--pane);
    overflow: hidden;
  }
  .on {
    background: var(--hover);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 3px;
    min-width: 0;
  }
  i {
    flex: none;
    width: 11px;
    height: 11px;
    margin-inline-end: 5px;
    border-radius: 4px;
    background: var(--color);
  }
  .name {
    flex: 1;
    min-width: 0;
    height: 24px;
    font-size: 13px;
    font-weight: 640;
  }
  input {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 6px;
    border: 0;
    border-radius: 7px;
    outline: 2px solid var(--accent);
    background: var(--raised);
    font-size: 13px;
    user-select: text;
  }
  .tool {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 25px;
    border-radius: 8px;
    color: var(--dim);
  }
  .tool:hover {
    background: var(--raised);
    color: var(--text);
  }
  .off {
    background: var(--bad);
    color: var(--ink);
  }
  .solo,
  .fx {
    background: var(--color);
    color: var(--ink);
  }
  .volume {
    --track: var(--raised);
    --tone: var(--color);
    padding-inline: 2px;
  }
  .on .volume {
    --track: var(--faint);
  }
  .tight {
    gap: 1px;
  }
</style>
