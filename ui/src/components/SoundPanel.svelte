<script lang="ts">
  import type { Id, PlayMode, Sound } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, t, tn } from "../lib/i18n.svelte";
  import { app, patchSound, press, soundColor } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import Hotkey from "./Hotkey.svelte";
  import Icon from "./Icon.svelte";
  import Select from "./Select.svelte";
  import Slider from "./Slider.svelte";
  import Swatches from "./Swatches.svelte";
  import Toggle from "./Toggle.svelte";

  let { sound, onclose, onduplicate, ondelete }: { sound: Sound; onclose: () => void; onduplicate: (id: Id) => void; ondelete: (id: Id) => void } = $props();

  let picking = $state(false);
  let volume = $state<number | null>(null);
  const color = $derived(soundColor(sound));
  const patch = (change: Partial<Sound>) => patchSound(sound.id, change);

  const modes = $derived<{ value: PlayMode | null; label: string }[]>([
    { value: null, label: t("mode.default", { mode: t(`mode.${app.settings.defaultMode}`) }) },
    ...(["restart", "toggle", "overlap", "hold", "loop"] as const).map((mode) => ({ value: mode, label: t(`mode.${mode}`) })),
  ]);
  const targets = $derived([
    { value: null, label: t("target.both") },
    { value: "others" as const, label: t("target.others") },
    { value: "me" as const, label: t("target.me") },
  ]);
</script>

<aside>
  <div class="cover" style:background={color}>
    <button class="emoji" aria-label={t("sound.emoji")} aria-expanded={picking} onclick={() => (picking = !picking)}>
      {#if sound.emoji}{sound.emoji}{:else}<Icon name="plus" />{/if}
    </button>
    <button class="close" aria-label={t("action.close")} onclick={onclose}><Icon name="close" /></button>
    <button class="wave" aria-label={t("sound.play", { title: sound.title })} onclick={() => press(sound)}>
      <Bars bars={sound.bars} count={52} />
    </button>
  </div>

  <div class="scroll">
    {#if picking}<EmojiPicker value={sound.emoji} onchange={(emoji) => ((picking = false), patch({ emoji }))} />{/if}

    <input
      class="title"
      dir="auto"
      aria-label={t("sound.title")}
      value={sound.title}
      onchange={(event) => event.currentTarget.value.trim() && patch({ title: event.currentTarget.value.trim() })}
      onkeydown={(event) => event.key === "Enter" && event.currentTarget.blur()}
    />
    <p class="dim small-text">{clock(sound.duration)}, {tn("sound.plays", sound.plays)}</p>

    <button class="btn trim" onclick={() => (app.sheet = { type: "edit", sound: sound.id })}>
      <Icon name="scissors" />{t("sound.trim")}
    </button>

    <div class="item">
      <span>{t("sound.hotkey")}</span>
      <Hotkey value={sound.hotkey} label={t("sound.hotkey")} owner={sound.id} onchange={(hotkey) => patch({ hotkey })} />
    </div>
    <div class="item">
      <span>{t("sound.volume")} <b class="num">{Math.round((volume ?? sound.volume) * 100)}%</b></span>
      <Slider
        label={t("sound.volume")}
        value={volume ?? sound.volume}
        max={2}
        boost
        reset={1}
        oninput={(value) => (volume = value)}
        onchange={(value) => ((volume = null), patch({ volume: value }))}
      />
    </div>
    <div class="item">
      <span>{t("sound.mode")}</span>
      <Select value={sound.mode} options={modes} label={t("sound.mode")} onchange={(mode) => patch({ mode })} />
    </div>
    <div class="item">
      <span>{t("sound.target")}</span>
      <Select value={sound.target} options={targets} label={t("sound.target")} onchange={(target) => patch({ target })} />
    </div>
    <div class="item switch">
      <span class="grow">{t("sound.solo")}</span>
      <Toggle on={sound.solo} label={t("sound.solo")} onchange={(solo) => patch({ solo })} />
    </div>
    <div class="item">
      <span>{t("sound.color")}</span>
      <Swatches value={sound.color} auto onchange={(value) => patch({ color: value })} />
    </div>
    {#if sound.source}
      <button class="source" onclick={() => call("open_url", { url: sound.source!.url })}>
        <Icon name="external" size={16} />
        <span class="clip">{t("sound.from", { author: sound.source.author ?? new URL(sound.source.url).hostname })}</span>
      </button>
    {/if}
    <div class="actions">
      <button class="btn small bare" onclick={() => onduplicate(sound.id)}><Icon name="copy" size={16} />{t("sound.duplicate")}</button>
      <button class="btn small bare delete" onclick={() => ondelete(sound.id)}><Icon name="trash" size={16} />{t("action.delete")}</button>
    </div>
  </div>
</aside>

<style>
  aside {
    flex: none;
    display: flex;
    flex-direction: column;
    width: clamp(264px, 28vw, 304px);
    margin-bottom: 12px;
    margin-inline-end: 12px;
    border-radius: 22px;
    background: var(--pane);
    overflow: hidden;
    animation: enter 0.28s var(--ease);
  }
  .cover {
    position: relative;
    flex: none;
    height: 128px;
    color: var(--ink);
  }
  .emoji {
    position: absolute;
    top: 14px;
    inset-inline-start: 18px;
    display: grid;
    place-items: center;
    width: 54px;
    height: 54px;
    border-radius: 16px;
    background: rgb(255 255 255 / 0.3);
    font-size: 32px;
  }
  .emoji:hover {
    background: rgb(255 255 255 / 0.45);
  }
  .close {
    position: absolute;
    top: 12px;
    inset-inline-end: 12px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 10px;
  }
  .close:hover {
    background: rgb(20 14 8 / 0.13);
  }
  .wave {
    position: absolute;
    inset-inline: 18px;
    bottom: 12px;
    height: 36px;
    opacity: 0.7;
  }
  .wave:hover {
    opacity: 1;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 14px 18px 18px;
  }
  .title {
    width: 100%;
    margin: 4px 0 2px -8px;
    padding: 4px 8px;
    border: 0;
    border-radius: 9px;
    background: none;
    font-size: 20px;
    font-weight: 720;
    letter-spacing: -0.02em;
    user-select: text;
  }
  .title:hover,
  .title:focus {
    background: var(--raised);
    outline: none;
  }
  .trim {
    width: 100%;
    margin: 14px 0 4px;
  }
  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 7px;
    margin-top: 16px;
  }
  .item > span {
    font-weight: 600;
    font-size: 13px;
  }
  .item b {
    float: inline-end;
    color: var(--dim);
    font-weight: 560;
  }
  .switch {
    display: flex;
    align-items: center;
  }
  .source {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin-top: 20px;
    color: var(--dim);
    font-size: 13px;
  }
  .source:hover {
    color: var(--text);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    margin: 12px -10px 0;
  }
  .delete:hover {
    color: var(--bad);
  }
</style>
