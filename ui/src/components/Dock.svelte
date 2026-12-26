<script lang="ts">
  import { call } from "../lib/bridge";
  import { clock, maybe, t, tn } from "../lib/i18n.svelte";
  import { app, attempt, saveSettings, soundColor, toggleHearSelf, toggleVoice } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import Icon from "./Icon.svelte";
  import Slider from "./Slider.svelte";
  import Toggle from "./Toggle.svelte";
  import Yapper from "./Yapper.svelte";

  const voice = $derived(app.currentVoice ?? app.voices[0]);
  const latest = $derived(app.playing.at(-1));
  const sound = $derived(latest && app.byId.get(latest.sound));
  const level = $derived(app.voice.on ? app.levels.voice : app.levels.mic);

  const status = $derived.by(() => {
    const { route } = app.settings;
    if (route === "off") return { text: t("mic.off"), fix: true };
    if (route === "direct" && !app.mic.attached) return { text: t("mic.notConnected"), fix: true };
    if (route === "direct" && app.mic.outdated) return { text: t("mic.outdated"), fix: true };
    if (route === "virtual" && !app.settings.virtualOutput && app.platform !== "linux")
      return { text: t("mic.noCable"), fix: true };
    return app.mic.live
      ? { text: t("mic.live"), live: true }
      : { text: t("mic.waiting") };
  });

  // Dragging a slider must not write settings sixty times a second.
  let monitor = $state<number | null>(null);
  let others = $state<number | null>(null);

  function seek(event: MouseEvent) {
    if (!latest) return;
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    let part = (event.clientX - box.left) / box.width;
    if (document.documentElement.dir === "rtl") part = 1 - part;
    call("seek", { id: latest.id, seconds: part * latest.duration }).catch(() => {});
  }
</script>

<footer>
  <div class="voice">
    {#if voice}
      <button class={["face", { off: !app.voice.on }]} style:background={voice.color} aria-label={t("voice.open")} onclick={() => (app.page = "voices")}>
        <Yapper look={voice.look} color={voice.color} open={level * 2.2} />
      </button>
      <div class="grow">
        <strong class="clip">{app.voice.on ? maybe(`voice.${voice.id}`, voice.name) : t("voice.yours")}</strong>
        <span class="dim small-text clip">{app.voice.on ? t("voice.effectsOn") : t("voice.effectsOff")}</span>
      </div>
      <Toggle on={app.voice.on} label={t("voice.effects")} onchange={toggleVoice} />
      <button class={["btn icon small bare", { on: app.voice.hearSelf }]} aria-pressed={app.voice.hearSelf} aria-label={t("voice.hearSelf")} title={t("voice.hearSelf")} onclick={() => toggleHearSelf()}>
        <Icon name="ear" size={19} />
      </button>
    {/if}
  </div>

  <div class="now">
    {#if latest}
      <button class="btn icon small" aria-label={latest.paused ? t("action.resume") : t("action.pause")} onclick={() => attempt(call("pause", { id: latest.id, paused: !latest.paused }))}>
        <Icon name={latest.paused ? "play" : "pause"} size={17} />
      </button>
      <div class="grow">
        <div class="row line">
          <strong class="clip" dir="auto">{sound?.title ?? t("sound.preview")}</strong>
          {#if app.playing.length > 1}<span class="dim small-text">{tn("dock.more", app.playing.length - 1)}</span>{/if}
          <span class="grow"></span>
          <span class="dim small-text num">{clock(latest.position)} / {clock(latest.duration)}</span>
        </div>
        <button class="track" aria-label={t("action.seek")} onclick={seek} style:color={sound ? soundColor(sound) : "var(--accent)"}>
          <Bars bars={sound?.bars ?? new Array(96).fill(90)} count={84} played={latest.position / Math.max(0.05, latest.duration)} />
        </button>
      </div>
      <button class="btn small" onclick={() => attempt(call("stop_all"))}><Icon name="stop" size={16} />{t("action.stopAll")}</button>
    {:else}
      <span class={["light", { live: status.live, fix: status.fix }]}></span>
      <span class={["grow", { dim: !status.live }]}>{status.text}</span>
      {#if status.fix}
        <button class="btn small main" onclick={() => ((app.settingsSection = "audio"), (app.page = "settings"))}>{t("mic.fix")}</button>
      {/if}
    {/if}
  </div>

  <div class="volumes">
    <span title={t("volume.me")}><Icon name="headphones" /></span>
    <Slider
      label={t("volume.me")}
      value={monitor ?? app.settings.monitorVolume}
      max={1.5}
      reset={1}
      oninput={(value) => (monitor = value)}
      onchange={(value) => saveSettings({ monitorVolume: value }).then(() => (monitor = null))}
    />
    <span title={t("volume.others")}><Icon name="people" /></span>
    <Slider
      label={t("volume.others")}
      value={others ?? app.settings.micVolume}
      max={1.5}
      reset={1}
      oninput={(value) => (others = value)}
      onchange={(value) => saveSettings({ micVolume: value }).then(() => (others = null))}
    />
  </div>
</footer>

<style>
  footer {
    flex: none;
    display: grid;
    grid-template-columns: minmax(250px, 300px) minmax(0, 1fr) 190px;
    align-items: center;
    gap: 26px;
    height: 78px;
    margin: 0 12px 12px;
    padding-inline: 11px 20px;
    border-radius: 22px;
    background: var(--pane);
  }
  .voice,
  .now {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .face {
    flex: none;
    width: 56px;
    height: 56px;
    padding: 7px 7px 0;
    border-radius: 15px;
    overflow: hidden;
    transition: filter 0.2s, transform 0.16s var(--ease);
  }
  .face:hover {
    transform: scale(1.05);
  }
  .off {
    filter: grayscale(1) brightness(0.72);
  }
  .voice strong,
  .voice span {
    display: block;
  }
  .on {
    background: var(--accent);
    color: var(--ink);
  }
  .on:hover {
    background: var(--accent);
    color: var(--ink);
  }
  .line {
    gap: 8px;
  }
  .track {
    display: block;
    width: 100%;
    height: 26px;
    margin-top: 2px;
  }
  .light {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--faint);
  }
  .light.live {
    background: var(--good);
  }
  .light.fix {
    background: var(--bad);
  }
  .volumes {
    display: grid;
    grid-template-columns: 18px 1fr;
    align-items: center;
    gap: 4px 12px;
    color: var(--dim);
  }
  @media (max-width: 980px) {
    footer {
      grid-template-columns: 226px minmax(0, 1fr) 140px;
      gap: 16px;
    }
  }
</style>
