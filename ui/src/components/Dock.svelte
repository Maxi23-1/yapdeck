<script lang="ts">
  import { untrack } from "svelte";
  import { call } from "../lib/bridge";
  import { clock, language, maybe, number, t, tn } from "../lib/i18n.svelte";
  import { NEUTRAL, pose } from "../lib/quick";
  import { isRunning, queue, togglePause } from "../lib/queue.svelte";
  import { app, attempt, playingTitle, saveSettings, setQuick, soundColor, toggleHearSelf, toggleVoice, trySettings, watchListeners } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import Icon from "./Icon.svelte";
  import NowPlaying from "./NowPlaying.svelte";
  import Seek from "./Seek.svelte";
  import Slider from "./Slider.svelte";
  import Toggle from "./Toggle.svelte";
  import Yapper from "./Yapper.svelte";

  const voice = $derived(app.currentVoice ?? app.voices[0]);
  const pressed = $derived(app.playing.findLast((item) => item.id !== app.queue.playing));
  /** The queue's sound, which does not leave while it is between two of them. */
  const turn = $derived.by(() => {
    if (!queue.live || !queue.current) return null;
    const { item } = queue.current;
    return queue.playing ?? { id: 0, sound: item.id, position: 0, duration: item.duration, paused: false, looping: false };
  });
  // Pads that are pressed on top come and go, so the queue stays in sight unless it is paused.
  const latest = $derived(isRunning() ? (turn ?? pressed) : (pressed ?? turn));
  const steering = $derived(!!turn && latest === turn);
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

  <div class={["now", { steering }]}>
    {#if listing && app.playing.length}<NowPlaying onclose={() => (listing = false)} />{/if}
    {#if latest}
      {const paused = $derived(steering ? !isRunning() : latest.paused)}
      <div class="keys">
        {#if steering}<button class="btn icon small step" aria-label={t("queue.previous")} title={t("queue.previous")} onclick={() => attempt(call("queue_previous"))}><Icon name="previous" size={17} /></button>{/if}
        <button class="btn icon small" aria-label={paused ? t("action.resume") : t("action.pause")} title={paused ? t("action.resume") : t("action.pause")} onclick={() => (steering ? togglePause() : attempt(call("pause", { id: latest.id, paused: !paused })))}>
          <Icon name={paused ? "play" : "pause"} size={17} />
        </button>
        {#if steering}<button class="btn icon small step" aria-label={t("queue.skip")} title={t("queue.skip")} onclick={() => attempt(call("queue_next"))}><Icon name="next" size={17} /></button>{/if}
      </div>
      <div class="grow">
        <div class="row line">
          <strong class="clip grow" dir="auto">{playingTitle(latest)}</strong>
          <span class="dim small-text num time">{clock(latest.position)}<span class="whole">&nbsp;/ {clock(latest.duration)}</span></span>
        </div>
        <div class="track" style:color={sound ? soundColor(sound) : "var(--accent)"}>
          {#snippet bars(part: number)}<Bars bars={sound?.bars ?? new Array(96).fill(90)} count={84} played={Math.round(part * 420) / 420} />{/snippet}
          {#if latest.id}<Seek item={latest} title={playingTitle(latest)} children={bars} />{:else}{@render bars(0)}{/if}
        </div>
      </div>
      <button class="btn icon small stop" aria-label={t("action.stop")} title={t("action.stop")} onclick={() => attempt(call("stop", { id: latest.id }))}><Icon name="stop" size={17} /></button>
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

  <button
    class={["btn icon queue", { main: queue.open, aimed: queue.drop && "queue" in queue.drop }]}
    data-queue=""
    data-queue-button
    aria-expanded={queue.open}
    aria-label={queue.waiting ? `${t("queue.title")}, ${tn("sounds.count", queue.waiting)}` : t("queue.title")}
    title={t("queue.title")}
    onclick={() => (queue.open = !queue.open)}
  >
    <Icon name="queue" size={20} />
    {#if queue.waiting}{#key queue.waiting}<span class="badge num">{queue.waiting > 99 ? "99+" : number(queue.waiting)}</span>{/key}{/if}
  </button>
</footer>

<style>
  footer {
    flex: none;
    display: grid;
    grid-template-columns: minmax(250px, 300px) minmax(0, 1fr) 224px auto;
    align-items: center;
    gap: 26px;
    height: 78px;
    margin: 0 12px 12px;
    padding-inline: 11px 16px;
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
  .keys {
    display: flex;
    flex: none;
    gap: 4px;
  }
  .step {
    background: none;
  }
  :global([dir="rtl"]) .step :global(svg) {
    transform: scaleX(-1);
  }
  .queue {
    position: relative;
    width: 44px;
    height: 44px;
    border-radius: 14px;
  }
  .queue.aimed {
    background: var(--accent);
    color: var(--ink);
    transform: scale(1.12);
  }
  .badge {
    position: absolute;
    top: -5px;
    inset-inline-end: -5px;
    min-width: 20px;
    padding: 0 5px;
    border-radius: 10px;
    background: var(--accent);
    color: var(--ink);
    font-size: 12px;
    font-weight: 720;
    line-height: 20px;
    text-align: center;
    animation: bump 0.3s var(--ease);
  }
  @keyframes bump {
    from {
      transform: scale(1.5);
    }
  }
  .many {
    padding: 0 10px;
    gap: 6px;
  }
  .track {
    --lift: 26px;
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
      grid-template-columns: 250px minmax(0, 1fr) 178px auto;
      gap: 16px;
    }
    .steering .stop,
    .whole {
      display: none;
    }
    .voice {
      gap: 8px;
    }
  }
  @media (max-width: 860px) {
    footer {
      grid-template-columns: auto minmax(0, 1fr) 164px auto;
      gap: 14px;
    }
    .voice .grow {
      display: none;
    }
    .now {
      gap: 9px;
    }
  }
</style>
