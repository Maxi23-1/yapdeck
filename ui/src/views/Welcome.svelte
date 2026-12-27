<script lang="ts">
  import { onMount } from "svelte";
  import type { DetectedApp, Voice } from "../lib/api";
  import { call } from "../lib/bridge";
  import { LANGUAGES, language, maybe, setLanguage, t, tn, type Key } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { app, attempt, chooseVoice, saveSettings, toggleHearSelf, watchLevels } from "../lib/state.svelte";
  import Haul from "../components/Haul.svelte";
  import Hotkey from "../components/Hotkey.svelte";
  import Icon, { type IconName } from "../components/Icon.svelte";
  import Logo from "../components/Logo.svelte";
  import MicSetup from "../components/MicSetup.svelte";
  import Select from "../components/Select.svelte";
  import Titlebar from "../components/Titlebar.svelte";
  import WelcomeSearch from "../components/WelcomeSearch.svelte";
  import Yapper from "../components/Yapper.svelte";

  const STEPS = ["hello", "mic", "output", "voice", "sounds", "finish"] as const;
  type Step = (typeof STEPS)[number];
  const COLORS: Record<Step, number> = { hello: 9, mic: 2, output: 6, voice: 8, sounds: 4, finish: 1 };
  const FACES: Record<Step, { body: string; eyes: string; mouth: string; top: string }> = {
    hello: { body: "blob", eyes: "big", mouth: "smile", top: "none" },
    mic: { body: "round", eyes: "dot", mouth: "open", top: "headset" },
    output: { body: "wide", eyes: "sleepy", mouth: "small", top: "headset" },
    voice: { body: "bot", eyes: "visor", mouth: "grill", top: "antenna" },
    sounds: { body: "spiky", eyes: "star", mouth: "teeth", top: "none" },
    finish: { body: "blob", eyes: "wink", mouth: "tongue", top: "crown" },
  };

  let at = $state(0);
  const step = $derived(STEPS[at]);
  const color = $derived(PALETTE[COLORS[step]]);
  const open = $derived(Math.min(1, (app.voice.on ? app.levels.voice : app.levels.mic) * 2.4));

  let found = $state.raw<DetectedApp[]>([]);
  let starter = $state<"idle" | "busy" | "done">("idle");

  onMount(() => {
    call("detect_apps").then((apps) => (found = apps)).catch(() => {});
    call("devices").then((devices) => (app.devices = devices)).catch(() => {});
    call("mic_status").then((mic) => (app.mic = mic)).catch(() => {});
    return watchLevels();
  });

  const TASTE = ["clean", "helium", "dark-overlord", "walkie-talkie", "monotone-bot", "cathedral", "nervous-goat", "chart-topper"];
  const samples = $derived.by(() => {
    const picked = TASTE.map((id) => app.voices.find((voice) => voice.id === id)).filter((voice): voice is Voice => !!voice);
    const rest = app.voices.filter((voice) => !picked.includes(voice));
    return [...picked, ...rest].slice(0, 8);
  });
  const outputs = $derived([
    { value: null as string | null, label: t("audio.systemDefault") },
    ...app.devices.outputs.filter((device) => !device.isVirtual).map((device) => ({ value: device.id as string | null, label: device.name })),
  ]);

  async function addStarter() {
    starter = "busy";
    starter = (await attempt(call("add_starter_sounds").then(() => true))) ? "done" : "idle";
  }

  async function fromApp(item: DetectedApp) {
    const files = await attempt(call("read_list", { path: item.path }));
    if (files) app.sheet = { type: "files", files, title: item.app };
  }

  async function finish() {
    if (app.voice.hearSelf) toggleHearSelf(false);
    app.page = "sounds";
    await saveSettings({ onboarded: true });
  }

  const TIPS: [IconName, Key, Key][] = [
    ["scissors", "tip.edit", "tip.editAbout"],
    ["link", "tip.link", "tip.linkAbout"],
    ["phone", "tip.phone", "tip.phoneAbout"],
    ["sliders", "tip.lab", "tip.labAbout"],
  ];
</script>

<div class="welcome">
  <Titlebar bare />
  <div class="stage" style:background={color}>
    {#key step}
      <div class="creature"><Yapper look={FACES[step]} {color} open={step === "hello" ? Math.max(0.35, open) : open} lively /></div>
    {/key}
  </div>
  <section>
    <div class="scroll">
      {#key step}
        <div class="content">
          {#if step === "hello"}
            <Logo size={48} />
            <h1>{t("welcome.title")}</h1>
            <p>{t("welcome.about")}</p>
            <div class="narrow">
              <Select
                label={t("app.language")}
                value={app.settings.language ?? language()}
                options={Object.entries(LANGUAGES).map(([value, label]) => ({ value, label }))}
                onchange={(value) => (setLanguage(value), saveSettings({ language: value }))}
              />
            </div>
          {:else if step === "mic"}
            <h1>{t("welcome.mic")}</h1>
            <p>{t("welcome.micAbout")}</p>
            <div class="stack"><MicSetup /></div>
          {:else if step === "output"}
            <h1>{t("welcome.output")}</h1>
            <p>{t("welcome.outputAbout")}</p>
            <div class="stack">
              <Select label={t("audio.output")} value={app.settings.output} options={outputs} onchange={(output) => saveSettings({ output })} />
            </div>
          {:else if step === "voice"}
            <h1>{t("welcome.voice")}</h1>
            <p>{t("welcome.voiceAbout")}</p>
            <div class="voices">
              {#each samples as voice (voice.id)}
                <button aria-pressed={app.voice.current === voice.id} style:background={voice.color} onclick={() => { chooseVoice(voice.id); if (!app.voice.hearSelf) toggleHearSelf(true); }}>
                  <span><Yapper look={voice.look} color={voice.color} open={app.voice.current === voice.id ? open : 0} /></span>
                  <strong>{maybe(`voice.${voice.id}`, voice.name)}</strong>
                </button>
              {/each}
            </div>
            <div class="row"><button class="btn" aria-pressed={app.voice.hearSelf} onclick={() => toggleHearSelf()}><Icon name="ear" />{app.voice.hearSelf ? t("welcome.stopHearing") : t("voice.hearSelf")}</button><span class="dim small-text">{t("voice.useHeadphones")}</span></div>
          {:else if step === "sounds"}
            <h1>{t("welcome.sounds")}</h1>
            <p>{t("welcome.soundsAbout")}</p>
            <div class="stack">
              <button class="choice" disabled={starter !== "idle"} onclick={addStarter}>
                <span style:background={PALETTE[9]}><Icon name={starter === "done" ? "check" : "bolt"} size={24} /></span>
                <div><strong>{starter === "done" ? t("welcome.starterDone") : t("welcome.starter")}</strong><small>{t("welcome.starterAbout")}</small></div>
              </button>
              {#each found as item (item.path)}
                <button class="choice" onclick={() => fromApp(item)}>
                  <span style:background={PALETTE[8]}><Icon name="download" size={24} /></span>
                  <div><strong>{t("add.fromApp", { app: item.app })}</strong><small>{tn("sounds.count", item.count)}</small></div>
                </button>
              {/each}
              <button class="choice" onclick={() => (app.sheet = { type: "add" })}>
                <span style:background={PALETTE[6]}><Icon name="folder" size={24} /></span>
                <div><strong>{t("welcome.own")}</strong><small>{t("welcome.ownAbout")}</small></div>
              </button>
              <Haul />
            </div>
          {:else}
            <h1>{t("welcome.finish")}</h1>
            <p>{t("welcome.finishAbout")}</p>
            <div class="keys">
              <strong>{t("keys.stop")}</strong>
              <Hotkey label={t("keys.stop")} value={app.settings.stopKey} onchange={(stopKey) => saveSettings({ stopKey })} />
              <strong>{t("keys.voice")}</strong>
              <Hotkey label={t("keys.voice")} value={app.settings.voiceKey} onchange={(voiceKey) => saveSettings({ voiceKey })} />
            </div>
            <div class="tips">
              {#each TIPS as [icon, title, about] (title)}
                <div><Icon name={icon} size={22} /><strong>{t(title)}</strong><small>{t(about)}</small></div>
              {/each}
            </div>
          {/if}
        </div>
      {/key}
    </div>
    <footer>
      <div class="dots" aria-label={t("welcome.step", { step: at + 1, total: STEPS.length })}>
        {#each STEPS as name, index (name)}<i class={{ on: index <= at }} style:background={index <= at ? color : undefined}></i>{/each}
      </div>
      {#if at > 0}<button class="btn big bare" onclick={() => at--}>{t("action.back")}</button>
      {:else}<button class="btn big bare" onclick={() => finish()}>{t("welcome.skip")}</button>{/if}
      {#if step === "finish"}
        <button class="btn big main" onclick={() => finish()}>{t("welcome.open")}</button>
      {:else}
        <button class="btn big main" onclick={() => at++}>{t("action.next")}</button>
      {/if}
    </footer>
  </section>
  {#if app.exploring}<WelcomeSearch {color} onclose={() => (app.exploring = false)} />{/if}
</div>

<style>
  .welcome {
    position: relative;
    display: flex;
    height: 100%;
    overflow: clip;
  }
  .stage {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 42%;
    color: var(--ink);
    transition: background 0.45s;
    overflow: hidden;
  }
  .welcome > :global(header) {
    position: absolute;
    inset: 0 0 auto;
    z-index: 1;
  }
  .welcome > :global(header .brand) {
    visibility: hidden;
  }
  .creature {
    position: absolute;
    inset: auto 0 -7%;
    margin: auto;
    width: min(94%, 62vh);
    aspect-ratio: 1;
    animation: pop 0.5s var(--ease);
  }
  @keyframes pop {
    from {
      transform: translateY(45%) rotate(-7deg);
    }
  }
  section {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    /* The window buttons float there. */
    padding-top: 48px;
  }
  .scroll {
    flex: 1;
    display: grid;
    align-items: safe center;
    overflow-y: auto;
    padding: 0 52px 10px;
  }
  .content {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    max-width: 590px;
    animation: rise 0.32s var(--ease);
  }
  h1 {
    font-size: clamp(32px, 4vw, 46px);
    font-weight: 800;
    letter-spacing: -0.042em;
    line-height: 1;
    text-wrap: balance;
  }
  p {
    max-width: 54ch;
    font-size: 16px;
    line-height: 1.5;
    color: var(--dim);
  }
  .narrow {
    width: 250px;
    margin-top: 8px;
  }
  .stack {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    margin-top: 6px;
  }
  .voices {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 10px;
    margin-top: 6px;
  }
  .voices button {
    display: grid;
    justify-items: center;
    gap: 4px;
    padding: 12px 8px 10px;
    border-radius: 18px;
    color: var(--ink);
    text-align: center;
    transition: transform 0.14s var(--ease);
  }
  .voices button:hover {
    transform: translateY(-3px);
  }
  .voices button[aria-pressed="true"] {
    box-shadow: 0 0 0 3px var(--bg), 0 0 0 6px var(--text);
  }
  .voices span {
    width: 62px;
    height: 62px;
  }
  .voices strong {
    font-size: 13px;
    line-height: 1.15;
  }
  .choice {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 13px;
    border-radius: 20px;
    background: var(--pane);
  }
  .choice:hover {
    background: var(--raised);
  }
  .choice > span {
    display: grid;
    place-items: center;
    flex: none;
    width: 52px;
    height: 52px;
    border-radius: 15px;
    color: var(--ink);
  }
  .choice strong,
  .choice small {
    display: block;
  }
  .choice strong {
    font-size: 16px;
  }
  small {
    font-size: 13.5px;
    line-height: 1.4;
    color: var(--dim);
  }
  .keys {
    display: grid;
    grid-template-columns: 1fr 200px;
    align-items: center;
    gap: 8px 20px;
    padding: 16px 18px;
    border-radius: 20px;
    background: var(--pane);
  }
  .tips {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 18px 24px;
    margin-top: 6px;
  }
  .tips strong,
  .tips small {
    display: block;
  }
  .tips strong {
    margin-top: 7px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 18px 40px 30px 52px;
  }
  .dots {
    flex: 1;
    display: flex;
    min-width: 0;
    gap: 6px;
  }
  .dots i {
    flex: 0 1 26px;
    height: 7px;
    border-radius: 9px;
    background: var(--raised);
    transition: background 0.3s;
  }
  @media (max-width: 960px) {
    .scroll {
      padding-inline: 30px;
    }
    footer {
      padding: 14px 22px 20px 30px;
    }
    footer .btn {
      padding: 0 17px;
    }
  }
</style>
