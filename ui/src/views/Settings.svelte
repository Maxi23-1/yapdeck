<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import type { PlayMode, Profile, RemoteInfo, Settings } from "../lib/api";
  import { call, pickFiles, pickSavePath } from "../lib/bridge";
  import { LANGUAGES, maybe, number, t, tn, type Key } from "../lib/i18n.svelte";
  import { app, attempt, saveSettings, toast, toggleHearSelf, trySettings, watchLevels } from "../lib/state.svelte";
  import Hotkey from "../components/Hotkey.svelte";
  import Icon, { type IconName } from "../components/Icon.svelte";
  import NoiseFilter from "../components/NoiseFilter.svelte";
  import Logo from "../components/Logo.svelte";
  import MicSetup from "../components/MicSetup.svelte";
  import Select from "../components/Select.svelte";
  import Slider from "../components/Slider.svelte";
  import Swatches from "../components/Swatches.svelte";
  import Toggle from "../components/Toggle.svelte";

  const SECTIONS: [string, IconName, Key][] = [
    ["audio", "mic", "settings.audio"],
    ["playback", "play", "settings.playback"],
    ["hotkeys", "keyboard", "settings.hotkeys"],
    ["look", "palette", "settings.look"],
    ["remote", "phone", "settings.remote"],
    ["app", "sliders", "settings.app"],
    ["games", "game", "settings.games"],
    ["about", "info", "settings.about"],
  ];

  const s = $derived(app.settings);
  const save = (patch: Partial<Settings>) => saveSettings(patch);
  let dragging = $state<Partial<Record<keyof Settings, number>>>({});

  const outputs = $derived([
    { value: null as string | null, label: t("audio.systemDefault") },
    ...app.devices.outputs.filter((device) => !device.isVirtual).map((device) => ({ value: device.id as string | null, label: device.name })),
  ]);
  const modes = $derived((["restart", "toggle", "overlap", "hold", "loop"] as PlayMode[]).map((mode) => ({ value: mode, label: t(`mode.${mode}`) })));
  const languages = $derived([
    { value: null as string | null, label: t("app.systemLanguage") },
    ...Object.entries(LANGUAGES).map(([value, label]) => ({ value: value as string | null, label })),
  ]);

  const KEYS: [keyof Settings & `${string}Key`, Key][] = [
    ["stopKey", "keys.stop"],
    ["voiceKey", "keys.voice"],
    ["hearSelfKey", "keys.hearSelf"],
    ["nextVoiceKey", "keys.nextVoice"],
    ["previousVoiceKey", "keys.previousVoice"],
    ["randomKey", "keys.random"],
    ["muteSoundsKey", "keys.mute"],
    ["muteMicKey", "keys.muteMic"],
    ["queuePauseKey", "keys.queuePause"],
    ["queueNextKey", "keys.queueNext"],
    ["queuePreviousKey", "keys.queuePrevious"],
    ["showKey", "keys.show"],
  ];

  let remote = $state.raw<RemoteInfo | null>(null);

  /** With the key that lets a Stream Deck or another browser in. */
  async function copyLink() {
    if (!remote?.urls[0]) return;
    await navigator.clipboard.writeText(remote.urls[0]);
    toast(t("remote.copied"));
  }
  let storage = $state.raw<{ sounds: number; cache: number; path: string } | null>(null);
  let programs = $state.raw<{ program: string; title: string }[]>([]);
  let checked = $state(false);

  onMount(() => {
    call("devices").then((devices) => (app.devices = devices)).catch(() => {});
    call("mic_status").then((mic) => (app.mic = mic)).catch(() => {});
  });

  $effect(() => {
    if (app.settingsSection === "audio") return watchLevels();
    if (app.settingsSection === "app") call("storage").then((found) => (storage = found)).catch(() => {});
    if (app.settingsSection === "games") call("running_programs").then((found) => (programs = found)).catch(() => {});
    if (app.settingsSection === "remote") {
      void s.remote;
      const refresh = () => call("remote_info").then((found) => (remote = found)).catch(() => {});
      refresh();
      const timer = setInterval(refresh, 3000);
      return () => clearInterval(timer);
    }
  });

  const megabytes = (bytes: number) => `${number(bytes / 1048576, bytes < 10485760 ? 1 : 0)} MB`;

  async function backup() {
    const path = await pickSavePath("yapdeck-backup", "zip");
    if (path && (await attempt(call("export_backup", { path }).then(() => true)))) toast(t("app.backedUp"));
  }

  async function restore() {
    const [path] = await pickFiles({ filters: [{ name: "zip", extensions: ["zip"] }] });
    if (path && (await attempt(call("import_backup", { path }).then(() => true)))) toast(t("app.restored"));
  }

  async function checkUpdate() {
    app.update = (await attempt(call("check_update"))) ?? null;
    checked = true;
  }

  function addProfile() {
    const profile: Profile = { id: crypto.randomUUID().slice(0, 8), name: "", program: "", voice: null, hotkeys: true, talkKey: null };
    save({ profiles: [...s.profiles, profile] });
  }

  const changeProfile = (id: string, patch: Partial<Profile>) =>
    save({ profiles: s.profiles.map((profile) => (profile.id === id ? { ...profile, ...patch } : profile)) });
</script>

{#snippet row(title: string, about: string | null, control: Snippet, wide = false)}
  <div class={["setting", { wide }]}>
    <div class="grow"><strong>{title}</strong>{#if about}<p class="dim">{about}</p>{/if}</div>
    <div class="control">{@render control()}</div>
  </div>
{/snippet}

{#snippet toggle(key: keyof Settings, title: string, about: string | null = null)}
  <div class="setting">
    <div class="grow"><strong>{title}</strong>{#if about}<p class="dim">{about}</p>{/if}</div>
    <Toggle on={s[key] as boolean} label={title} onchange={(on) => save({ [key]: on })} />
  </div>
{/snippet}

{#snippet volume(key: "monitorVolume" | "micVolume" | "voiceVolume" | "duckSounds" | "noiseStrength" | "targetLoudness" | "stopFade", title: string, about: string | null, range: { min?: number; max: number; step?: number; reset: number; boost?: boolean }, show: (value: number) => string)}
  {const value = $derived(dragging[key] ?? s[key])}
  <div class="setting">
    <div class="grow"><strong>{title}</strong>{#if about}<p class="dim">{about}</p>{/if}</div>
    <div class="control slide">
      <Slider label={title} {value} text={show(value)} {...range} oninput={(next) => ((dragging[key] = next), trySettings({ [key]: next }))} onchange={(next) => save({ [key]: next }).then(() => delete dragging[key])} />
      <span class="num">{show(value)}</span>
    </div>
  </div>
{/snippet}

<div class="page">
  <nav aria-label={t("tab.settings")}>
    {#each SECTIONS as [id, icon, key] (id)}
      <button aria-current={app.settingsSection === id ? "page" : undefined} onclick={() => (app.settingsSection = id)}><Icon name={icon} size={19} />{t(key)}</button>
    {/each}
  </nav>

  <div class="scroll">
    <div class="body">
      {#if app.settingsSection === "audio"}
        <h1>{t("settings.audio")}</h1>
        <div class="group">
          <strong>{t("audio.microphone")}</strong>
          <div class="meter" aria-hidden="true"><i style:transform="scaleX({Math.min(1, Math.sqrt(app.levels.mic))})"></i></div>
          <MicSetup />
        </div>
        <div class="group">
          <div><strong>{t("noise.title")}</strong><p class="dim">{t("noise.about")}</p></div>
          <NoiseFilter />
          {#if s.noiseFilter !== "off"}
            <div>
              {@render volume("noiseStrength", t("noise.strength"), t("noise.strengthAbout"), { max: 1, step: 0.05, reset: 1 }, (v) => `${Math.round(v * 100)}%`)}
              {@render toggle("noiseSilence", t("noise.silence"), t("noise.silenceAbout"))}
            </div>
            <p class="tip dim"><Icon name="info" /><span class="grow">{t("noise.tip")}</span><button class={["btn small", { main: app.voice.hearSelf }]} aria-pressed={app.voice.hearSelf} onclick={() => toggleHearSelf()}><Icon name="ear" size={16} />{t("voice.hearSelf")}</button></p>
          {/if}
        </div>
        {#snippet output()}<Select label={t("audio.output")} value={s.output} options={outputs} onchange={(value) => save({ output: value })} />{/snippet}
        {@render row(t("audio.output"), t("audio.outputAbout"), output, true)}
        {@render volume("monitorVolume", t("volume.me"), t("volume.meAbout"), { max: 5, reset: 1, boost: true }, (v) => `${Math.round(v * 100)}%`)}
        {@render volume("micVolume", t("volume.others"), t("volume.othersAbout"), { max: 5, reset: 1, boost: true }, (v) => `${Math.round(v * 100)}%`)}
        {@render volume("voiceVolume", t("volume.voice"), t("volume.voiceAbout"), { max: 4, reset: 1, boost: true }, (v) => `${Math.round(v * 100)}%`)}
        {@render toggle("muteVoiceWhilePlaying", t("audio.mute"), t("audio.muteAbout"))}
        {@render volume("duckSounds", t("audio.duck"), t("audio.duckAbout"), { max: 30, step: 1, reset: 0 }, (v) => (v ? `-${v} dB` : t("audio.off")))}
      {:else if app.settingsSection === "playback"}
        <h1>{t("settings.playback")}</h1>
        {#snippet mode()}<Select label={t("playback.mode")} value={s.defaultMode} options={modes} onchange={(value) => save({ defaultMode: value })} />{/snippet}
        {@render row(t("playback.mode"), t("playback.modeAbout"), mode, true)}
        {@render toggle("soloByDefault", t("playback.solo"), t("playback.soloAbout"))}
        {@render toggle("matchLoudness", t("playback.match"), t("playback.matchAbout"))}
        {#if s.matchLoudness}
          {@render volume("targetLoudness", t("playback.target"), null, { min: -30, max: -8, step: 1, reset: -16 }, (v) => `${v} LUFS`)}
        {/if}
        {@render volume("stopFade", t("playback.fade"), null, { max: 2000, step: 20, reset: 60 }, (v) => `${number(v / 1000, 2)} s`)}
      {:else if app.settingsSection === "hotkeys"}
        <h1>{t("settings.hotkeys")}</h1>
        {@render toggle("hotkeysEnabled", t("keys.enabled"), t("keys.enabledAbout"))}
        {#each KEYS as [key, label] (key)}
          {#snippet hotkey()}<Hotkey label={t(label)} value={s[key] as string | null} onchange={(value) => save({ [key]: value })} />{/snippet}
          {@render row(t(label), null, hotkey, true)}
        {/each}
        <h2>{t("talk.title")}</h2>
        {@render toggle("autoTalk", t("talk.auto"), t("talk.autoAbout"))}
        {#if s.autoTalk}
          {#snippet talk()}<Hotkey label={t("talk.key")} value={s.talkKey} onchange={(value) => save({ talkKey: value })} />{/snippet}
          {@render row(t("talk.key"), t("talk.keyAbout"), talk, true)}
        {/if}
      {:else if app.settingsSection === "look"}
        <h1>{t("settings.look")}</h1>
        <div class="setting">
          <strong class="grow">{t("look.theme")}</strong>
          <div class="segments">
            {#each ["dark", "light", "system"] as const as theme (theme)}<button class="chip" aria-pressed={s.theme === theme} onclick={() => save({ theme })}>{t(`look.${theme}`)}</button>{/each}
          </div>
        </div>
        <div class="setting">
          <strong class="grow">{t("look.accent")}</strong>
          <div class="swatches"><Swatches value={s.accent} onchange={(accent) => save({ accent: accent ?? 9 })} /></div>
        </div>
        <div class="setting">
          <strong class="grow">{t("pads.style")}</strong>
          <div class="segments">
            {#each ["tile", "wave", "list"] as const as style (style)}<button class="chip" aria-pressed={s.padStyle === style} onclick={() => save({ padStyle: style })}>{t(`pads.${style}`)}</button>{/each}
          </div>
        </div>
        <div class="setting">
          <strong class="grow">{t("pads.size")}</strong>
          <div class="segments">
            {#each ["small", "medium", "large"] as const as size (size)}<button class="chip" aria-pressed={s.padSize === size} onclick={() => save({ padSize: size })}>{t(`pads.${size}`)}</button>{/each}
          </div>
        </div>
        {@render toggle("showHotkeys", t("look.hotkeys"))}
        {@render toggle("reduceMotion", t("look.motion"))}
      {:else if app.settingsSection === "remote"}
        <h1>{t("settings.remote")}</h1>
        <p class="lead dim">{t("remote.about")}</p>
        {@render toggle("remote", t("remote.enable"), t("remote.enableAbout"))}
        {#if s.remote && remote?.running}
          <div class="group pair">
            {#if remote.qr}<div class="qr">{@html remote.qr}</div>{/if}
            <div class="grow">
              <h2>{t("remote.scan")}</h2>
              <p class="dim">{t("remote.scanAbout")}</p>
              {#each remote.urls as url (url)}<code>{url.split("?")[0]}</code>{/each}
              <p class="clients"><Icon name="phone" size={16} />{tn("remote.clients", remote.clients)}</p>
              <div class="row">
                <button class="btn small" onclick={copyLink}>{t("remote.copy")}</button>
                <button class="btn small" onclick={async () => (remote = (await attempt(call("reset_remote_key"))) ?? remote)}>{t("remote.reset")}</button>
              </div>
            </div>
          </div>
          <div class="group">
            <strong>{t("remote.deck")}</strong>
            <p class="dim">{t("remote.deckAbout")}</p>
            <button class="btn small fit" onclick={() => call("open_url", { url: "https://github.com/Maxi23-1/yapdeck/blob/main/docs/STREAM-DECK.md" })}><Icon name="external" size={16} />{t("remote.deckGuide")}</button>
          </div>
        {/if}
      {:else if app.settingsSection === "app"}
        <h1>{t("settings.app")}</h1>
        {#snippet language()}<Select label={t("app.language")} value={s.language} options={languages} onchange={(value) => save({ language: value })} />{/snippet}
        {@render row(t("app.language"), null, language, true)}
        {@render toggle("autostart", t("app.autostart"))}
        {#if s.autostart}{@render toggle("startHidden", t("app.startHidden"))}{/if}
        {@render toggle("closeToTray", t("app.tray"), t("app.trayAbout"))}
        {@render toggle("sleepWhenMinimized", t("app.sleep"), t("app.sleepAbout"))}
        {@render toggle("checkUpdates", t("app.updates"))}
        <h2>{t("app.library")}</h2>
        {#if storage}
          <div class="setting">
            <div class="grow"><strong>{t("app.storage", { size: megabytes(storage.sounds) })}</strong><p class="dim clip path">{storage.path}</p></div>
            <button class="btn small" onclick={() => call("open_folder")}>{t("app.openFolder")}</button>
          </div>
        {/if}
        <div class="setting">
          <div class="grow"><strong>{t("app.backup")}</strong><p class="dim">{t("app.backupAbout")}</p></div>
          <button class="btn small" onclick={restore}>{t("app.restore")}</button>
          <button class="btn small" onclick={backup}>{t("app.makeBackup")}</button>
        </div>
        <div class="setting">
          <div class="grow"><strong>{t("app.tour")}</strong></div>
          <button class="btn small" onclick={() => save({ onboarded: false })}>{t("app.showTour")}</button>
        </div>
        <div class="setting">
          <div class="grow"><strong>{t("app.tips")}</strong><p class="dim">{t("app.tipsAbout")}</p></div>
          <button class="btn small" disabled={!s.seen.length} onclick={() => save({ seen: [] }).then(() => toast(t("app.tipsBack")))}>{t("app.showTour")}</button>
        </div>
      {:else if app.settingsSection === "games"}
        <h1>{t("settings.games")}</h1>
        <p class="lead dim">{t("games.about")}</p>
        {#each s.profiles as profile (profile.id)}
          <div class="group profile">
            <div class="row">
              <input class="field" dir="auto" placeholder={t("games.name")} aria-label={t("games.name")} value={profile.name} onchange={(event) => changeProfile(profile.id, { name: event.currentTarget.value })} />
              <button class="btn icon bare" aria-label={t("action.delete")} onclick={() => save({ profiles: s.profiles.filter((item) => item.id !== profile.id) })}><Icon name="trash" /></button>
            </div>
            <div class="fields">
              <div>
                <span>{t("games.program")}</span>
                <Select label={t("games.program")} value={profile.program} options={[...new Set([profile.program, ...programs.map((item) => item.program)])].map((program) => ({ value: program, label: program || t("games.pick") }))} onchange={(program) => changeProfile(profile.id, { program, name: profile.name || program.replace(/\.exe$/i, "") })} />
              </div>
              <div>
                <span>{t("games.voice")}</span>
                <Select label={t("games.voice")} value={profile.voice} options={[{ value: null as string | null, label: t("games.keepVoice") }, { value: "", label: t("games.noVoice") }, ...app.voices.map((voice) => ({ value: voice.id as string | null, label: voice.custom ? voice.name : maybe(`voice.${voice.id}`, voice.name) }))]} onchange={(voice) => changeProfile(profile.id, { voice })} />
              </div>
              <div>
                <span>{t("talk.key")}</span>
                <Hotkey label={t("talk.key")} value={profile.talkKey} onchange={(talkKey) => changeProfile(profile.id, { talkKey })} />
              </div>
            </div>
            <div class="row"><Toggle on={profile.hotkeys} label={t("keys.enabled")} onchange={(hotkeys) => changeProfile(profile.id, { hotkeys })} />{t("keys.enabled")}</div>
          </div>
        {/each}
        <button class="btn" onclick={addProfile}><Icon name="plus" />{t("games.add")}</button>
      {:else}
        <div class="about">
          <Logo size={92} open={0.9} />
          <h1>Yapdeck {app.version}</h1>
          <p class="dim">{t("about.text")}</p>
          <div class="row">
            <button class="btn" onclick={() => call("open_url", { url: "https://github.com/Maxi23-1/yapdeck" })}><Icon name="external" />GitHub</button>
            <button class="btn" onclick={() => call("open_url", { url: "https://github.com/Maxi23-1/yapdeck/issues/new/choose" })}><Icon name="warning" />{t("about.report")}</button>
            {#if app.update}
              <button class="btn main" onclick={() => (app.sheet = { type: "update" })}><Icon name="download" />{t("about.install", { version: app.update.version })}</button>
            {:else}
              <button class="btn" disabled={checked} onclick={checkUpdate}><Icon name="reset" />{checked ? t("about.latest") : t("about.check")}</button>
            {/if}
          </div>
          <p class="dim small-text">{t("about.license")}</p>
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .page {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  nav {
    flex: none;
    width: 214px;
    padding: 6px 6px 16px 12px;
    overflow-y: auto;
  }
  nav button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    height: 42px;
    padding: 0 13px;
    border-radius: 13px;
    color: var(--dim);
    font-weight: 580;
  }
  nav button:hover {
    color: var(--text);
  }
  nav button[aria-current] {
    background: var(--raised);
    color: var(--text);
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 6px 32px 40px;
  }
  .body {
    max-width: 720px;
  }
  h1 {
    margin-bottom: 18px;
  }
  .body > h2 {
    margin: 34px 0 6px;
  }
  .lead {
    max-width: 62ch;
    margin: -8px 0 14px;
  }
  .group {
    display: grid;
    gap: 12px;
    margin-bottom: 14px;
    padding: 20px;
    border-radius: 22px;
    background: var(--pane);
  }
  .group > div > p {
    margin-top: 2px;
    font-size: 13px;
  }
  .tip {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 13px;
    line-height: 1.4;
  }
  .group > strong,
  .group > div > strong {
    font-size: 15px;
  }
  .setting {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 60px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line);
  }
  .setting:last-child {
    border: 0;
  }
  .setting strong {
    font-weight: 600;
  }
  .setting p {
    margin-top: 2px;
    font-size: 13px;
    max-width: 52ch;
  }
  .setting .path {
    user-select: text;
  }
  .control {
    flex: none;
    min-width: 0;
  }
  .wide .control {
    width: 270px;
  }
  .slide {
    display: flex;
    align-items: center;
    gap: 14px;
    width: 270px;
  }
  .slide span {
    flex: none;
    width: 66px;
    text-align: end;
    color: var(--dim);
    white-space: nowrap;
  }
  .segments {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: 99px;
    background: var(--pane);
  }
  .segments .chip {
    height: 32px;
  }
  .swatches {
    max-width: 262px;
  }
  .meter {
    height: 8px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .meter i {
    display: block;
    height: 100%;
    background: var(--good);
    transform-origin: left;
    transition: transform 0.06s linear;
  }
  .pair {
    display: flex;
    align-items: center;
    gap: 26px;
    margin-top: 16px;
  }
  .qr {
    flex: none;
    width: 190px;
    padding: 12px;
    border-radius: 18px;
    background: #fff;
  }
  .qr :global(svg) {
    display: block;
    width: 100%;
    height: auto;
  }
  .pair p {
    margin: 5px 0 10px;
  }
  code {
    display: block;
    margin-bottom: 4px;
    font: 600 14px ui-monospace, "Cascadia Mono", Consolas, monospace;
    user-select: text;
  }
  .clients {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--dim);
  }
  .fit {
    justify-self: start;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
  }
  .fields span {
    display: block;
    margin-bottom: 6px;
    font-size: 13px;
    color: var(--dim);
  }
  .profile .field {
    font-weight: 620;
  }
  .about {
    display: grid;
    justify-items: start;
    gap: 14px;
    padding-top: 30px;
  }
  .about h1 {
    margin: 10px 0 0;
    font-size: 34px;
  }
  .about p {
    max-width: 56ch;
  }
</style>
