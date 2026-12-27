<script lang="ts">
  import { untrack } from "svelte";
  import { call } from "../lib/bridge";
  import { clock, language, maybe, number, t } from "../lib/i18n.svelte";
  import { NEUTRAL, pose } from "../lib/quick";
  import { app, attempt, playingTitle, saveSettings, setQuick, soundColor, toggleHearSelf, toggleVoice, trySettings, watchListeners } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import Icon from "./Icon.svelte";
  import NowPlaying from "./NowPlaying.svelte";
  import Slider from "./Slider.svelte";
  import Toggle from "./Toggle.svelte";
  import Yapper from "./Yapper.svelte";

  const voice = $derived(app.currentVoice ?? app.voices[0]);
  const latest = $derived(app.playing.at(-1));
  const sound = $derived(latest && app.byId.get(latest.sound));
  const level = $derived(app.voiceChanged ? app.levels.voice : app.levels.mic);

  const status = $derived.by(() => {
    const { route } = app.settings;
    if (app.mixer.micMuted) return { text: t("mic.muted"), muted: true };
    if (!app.looked) return { text: "" };
    if (route === "off") return { text: t("mic.off"), fix: true };
    if (route === "direct" && !app.mic.attached) return { text: t("mic.notConnected"), fix: true };
    if (route === "direct" && app.mic.outdated) return { text: t("mic.outdated"), fix: true };
    if (route === "virtual" && app.platform !== "linux" && !app.devices.outputs.some((device) => device.isVirtual))
      return { text: t("mic.noCable"), fix: true };
    if (app.mixer.sharing.length)
      return { text: t("mic.sharing", { names: new Intl.ListFormat(language()).format(app.mixer.sharing) }), sharing: true };
    if (app.bypass) {
      const { program: name, microphone } = app.bypass;
      return { text: microphone ? t("mic.elsewhere", { name, mic: microphone.name }) : t("mic.skipped", { name }), skipped: true };
    }
    return app.mic.live
      ? { text: t("mic.live"), live: true }
      : { text: t("mic.waiting") };
  });

  $effect(() => untrack(watchListeners));

  /** The list of everything that plays. */
  let listing = $state(false);
  $effect(() => {
    if (!app.playing.length) listing = false;
  });

  let monitor = $state<number | null>(null);
  let others = $state<number | null>(null);

  const percent = (value: number) => `${number(value * 100)}%`;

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
      <button class={["face", { off: !app.voiceChanged }]} style:background={voice.color} style:--pose={pose(app.quick)} aria-label={t("voice.open")} onclick={() => (app.page = "voices")}>
        <Yapper look={voice.look} color={voice.color} open={level * 2.2} />
      </button>
      <div class="grow">
        <strong class="clip">{app.voice.on ? maybe(`voice.${voice.id}`, voice.name) : t("voice.yours")}</strong>
        {#if app.quickOn}
          <button class="quick" aria-label={t("quick.onAbout")} title={t("quick.onAbout")} onclick={() => setQuick(NEUTRAL)}>
            <span class="clip">{t("quick.on")}</span><Icon name="close" size={12} />
          </button>
        {:else}
          <span class="dim small-text clip">{app.voice.on ? t("voice.effectsOn") : t("voice.effectsOff")}</span>
        {/if}
      </div>
      <Toggle on={app.voice.on} label={t("voice.effects")} onchange={toggleVoice} />
      <button class={["btn icon small bare", { on: app.voice.hearSelf }]} aria-pressed={app.voice.hearSelf} aria-label={t("voice.hearSelf")} title={t("voice.hearSelf")} onclick={() => toggleHearSelf()}>
        <Icon name="ear" size={19} />
      </button>
    {/if}
  </div>

  <div class="now">
    {#if listing && app.playing.length}<NowPlaying onclose={() => (listing = false)} />{/if}
    {#if latest}
      <button class="btn icon small" aria-label={latest.paused ? t("action.resume") : t("action.pause")} onclick={() => attempt(call("pause", { id: latest.id, paused: !latest.paused }))}>
        <Icon name={latest.paused ? "play" : "pause"} size={17} />
      </button>
      <div class="grow">
        <div class="row line">
          <strong class="clip grow" dir="auto">{playingTitle(latest)}</strong>
          <span class="dim small-text num time">{clock(latest.position)} / {clock(latest.duration)}</span>
        </div>
        <button class="track" aria-label={t("action.seek")} onclick={seek} style:color={sound ? soundColor(sound) : "var(--accent)"}>
          <Bars bars={sound?.bars ?? new Array(96).fill(90)} count={84} played={Math.round((latest.position / Math.max(0.05, latest.duration)) * 420) / 420} />
        </button>
      </div>
      <button class="btn icon small" aria-label={t("action.stop")} title={t("action.stop")} onclick={() => attempt(call("stop", { id: latest.id }))}><Icon name="stop" size={17} /></button>
      {#if app.playing.length > 1}
        <button class={["btn small many", { main: listing }]} data-now aria-expanded={listing} title={t("dock.playing")} onclick={() => (listing = !listing)}>
          <span class="num">{app.playing.length}</span><Icon name="list" size={16} />
        </button>
      {/if}
    {:else}
      {#if status.muted || status.sharing}
        <span class={["sign", { muted: status.muted }]}><Icon name={status.muted ? "micOff" : "people"} /></span>
      {:else}
        <span class={["light", { live: status.live, fix: status.fix || status.skipped }]}></span>
      {/if}
      <span class={["grow status", { dim: !status.live && !status.muted && !status.sharing && !status.skipped }]} title={status.text} dir="auto">{status.text}</span>
      {#if status.muted}
        <button class="btn small main" onclick={() => attempt(call("mute_mic", { on: false }))}>{t("mixer.unmute")}</button>
      {/if}
      {#if status.skipped}
        <button class="btn small main" onclick={() => (app.sheet = { type: "heard" })}>{t("connect.repair")}</button>
      {/if}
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
      text={percent(monitor ?? app.settings.monitorVolume)}
      max={5}
      boost
      reset={1}
      oninput={(value) => ((monitor = value), trySettings({ monitorVolume: value }))}
      onchange={(value) => saveSettings({ monitorVolume: value }).then(() => (monitor = null))}
    />
    <span class="num amount">{percent(monitor ?? app.settings.monitorVolume)}</span>
    <span title={t("volume.others")}><Icon name="people" /></span>
    <Slider
      label={t("volume.others")}
      value={others ?? app.settings.micVolume}
      text={percent(others ?? app.settings.micVolume)}
      max={5}
      boost
      reset={1}
      oninput={(value) => ((others = value), trySettings({ micVolume: value }))}
      onchange={(value) => saveSettings({ micVolume: value }).then(() => (others = null))}
    />
    <span class="num amount">{percent(others ?? app.settings.micVolume)}</span>
  </div>
</footer>

<style>
  footer {
    flex: none;
    display: grid;
    grid-template-columns: minmax(250px, 300px) minmax(0, 1fr) 224px;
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
  .face :global(svg) {
    transform: var(--pose);
    transition: transform 0.3s var(--ease);
  }
  .quick {
    display: flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    height: 21px;
    margin-top: 1px;
    padding-inline: 9px 6px;
    border-radius: 99px;
    background: var(--accent);
    color: var(--ink);
    font-size: 12.5px;
    font-weight: 640;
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
  .now {
    position: relative;
  }
  .line {
    gap: 12px;
  }
  .time {
    flex: none;
    white-space: nowrap;
  }
  .many {
    padding: 0 10px;
    gap: 6px;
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
  .sign {
    display: grid;
    place-items: center;
    flex: none;
    width: 36px;
    height: 36px;
    border-radius: 12px;
    background: #82da88;
    color: var(--ink);
  }
  .sign.muted {
    background: #ff7d68;
  }
  .status {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    line-height: 1.3;
  }
  .amount {
    font-size: 12.5px;
    font-weight: 600;
    text-align: end;
  }
  .volumes {
    display: grid;
    grid-template-columns: 18px 1fr 38px;
    align-items: center;
    gap: 4px 10px;
    color: var(--dim);
  }
  @media (max-width: 980px) {
    footer {
      grid-template-columns: 250px minmax(0, 1fr) 178px;
      gap: 16px;
    }
    .voice {
      gap: 8px;
    }
  }
</style>
