<script lang="ts">
  // For when a program records and nothing of Yapdeck gets to it, which in Discord is a setting.
  import { untrack } from "svelte";
  import type { AppError } from "../lib/api";
  import { call } from "../lib/bridge";
  import { language, t, type Key } from "../lib/i18n.svelte";
  import { app, attempt, saveSettings, watchListeners } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  /** What Discord calls things in English, for a Discord that speaks another language than Yapdeck. */
  const ENGLISH: Partial<Record<Key, string>> = {
    "discord.device": "Input Device",
    "discord.profile": "Input Profile",
    "discord.bypass": "Bypass System Audio Input Processing",
    "discord.noise": "Noise Suppression",
  };

  // The dock does this on every page, but it is not there during the welcome tour.
  $effect(() => (untrack(() => app.settings.onboarded) ? undefined : untrack(watchListeners)));

  let working = $state(false);
  let failed = $state(false);
  const bypass = $derived(app.bypass);
  const works = $derived(app.mic.live && !bypass);
  const microphone = $derived(app.devices.inputs.find((device) => (app.settings.input ? device.id === app.settings.input : device.isDefault))?.name ?? t("audio.systemDefault"));
  const improvable = $derived(app.mic.attached && !app.mic.everywhere && !works);

  async function improve() {
    working = true;
    try {
      app.mic = await call("attach_mic");
      failed = !app.mic.everywhere;
    } catch (error) {
      const { kind } = error as AppError;
      if (kind === "incompatible") failed = true;
      else if (kind !== "declined") await attempt(Promise.reject(error));
    }
    working = false;
  }
</script>

{#snippet step(number: number, title: string, about: string, setting?: Key)}
  <span class="number num">{number}</span>
  <div class="grow">
    <strong>{title}</strong>
    {#if setting && !language().startsWith("en") && ENGLISH[setting] !== t(setting)}<small class="english" lang="en" dir="ltr">{ENGLISH[setting]}</small>{/if}
    <small>{about}</small>
  </div>
{/snippet}

<Modal title={t("bypass.title")} width={620} {onclose}>
  {#snippet top()}
    <div class={["state", { works, skips: bypass }]} role="status">
      <span class="badge"><Icon name={works ? "check" : bypass ? "warning" : "mic"} size={20} /></span>
      <p class="grow">
        {#if works}{t("bypass.done")}
        {:else if bypass?.microphone}{t("mic.elsewhere", { name: bypass.program, mic: bypass.microphone.name })}
        {:else if bypass}{t("bypass.skips", { name: bypass.program })}
        {:else}{t("bypass.waiting")}{/if}
      </p>
      {#if bypass?.microphone}
        {const id = $derived(bypass.microphone.id)}
        <button class="btn small main" onclick={() => saveSettings({ input: id })}>{t("bypass.useThat")}</button>
      {/if}
    </div>
  {/snippet}

  {#if improvable && !bypass?.microphone}
    <div class="auto">
      <div class="grow">
        <strong>{t("bypass.auto")}</strong>
        <small>{working ? t("connect.working") : failed ? t("bypass.autoFailed") : t("bypass.autoAbout")}</small>
      </div>
      {#if working}<span class="spinner"></span>
      {:else if !failed}<button class="btn main" onclick={improve}><Icon name="wand" size={18} />{t("connect.repair")}</button>{/if}
    </div>
  {/if}

  <ol>
    <li>
      {@render step(1, t("bypass.openStep"), t("bypass.openAbout"))}
      <button class="btn small" onclick={() => attempt(call("open_discord"))}><Icon name="external" size={16} />{t("bypass.open")}</button>
    </li>
    <li>
      {@render step(2, t("bypass.choose", { setting: t("discord.device"), value: microphone }), t("connect.readyAbout"), "discord.device")}
    </li>
    <li>
      {@render step(3, t("bypass.choose", { setting: t("discord.profile"), value: t("discord.custom") }), t("bypass.profileAbout"), "discord.profile")}
      <span class="sample radio" aria-hidden="true"><i></i>{t("discord.custom")}</span>
    </li>
    <li class="important">
      {@render step(4, t("bypass.turnOff", { setting: t("discord.bypass") }), t("bypass.bypassAbout"), "discord.bypass")}
      <span class="sample flip" aria-hidden="true"><i></i></span>
    </li>
    <li>
      {@render step(5, t("bypass.choose", { setting: t("discord.noise"), value: t("discord.none") }), t("bypass.noiseAbout"), "discord.noise")}
      <span class="sample choice" aria-hidden="true">{t("discord.none")}<Icon name="chevron" size={14} /></span>
    </li>
  </ol>

  <p class="note">{t("bypass.others")}</p>
  <div class="last">
    <p class="note grow">{t("bypass.virtual")}</p>
    <button
      class="btn small"
      onclick={() => {
        saveSettings({ route: "virtual" });
        app.settingsSection = "audio";
        app.page = "settings";
        onclose();
      }}>{t("connect.useVirtual")}</button
    >
  </div>
</Modal>

<style>
  .state,
  .auto,
  li,
  .last {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .state {
    padding: 12px 14px;
    border-radius: 16px;
    background: var(--raised);
    line-height: 1.4;
    transition: background 0.25s;
  }
  .state.skips {
    background: color-mix(in srgb, #ffcb4a 18%, transparent);
  }
  .state.works {
    background: color-mix(in srgb, #82da88 22%, transparent);
  }
  .badge {
    display: grid;
    place-items: center;
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 12px;
    background: var(--hover);
  }
  .skips .badge {
    background: #ffcb4a;
    color: var(--ink);
  }
  .works .badge {
    background: #82da88;
    color: var(--ink);
  }
  .auto {
    margin-bottom: 8px;
    padding: 16px;
    border-radius: 16px;
    background: var(--raised);
  }
  ol {
    display: grid;
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: 13px 16px 13px 14px;
    border-radius: 16px;
    background: var(--raised);
  }
  li.important {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .number {
    display: grid;
    place-items: center;
    flex: none;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: var(--hover);
    font-weight: 700;
  }
  .important .number {
    background: var(--accent);
    color: var(--ink);
  }
  strong,
  small {
    display: block;
    line-height: 1.35;
  }
  small {
    margin-top: 3px;
    font-size: 13px;
    color: var(--dim);
  }
  .english {
    width: fit-content;
    color: var(--text);
    opacity: 0.85;
  }
  .btn.small {
    flex: none;
  }
  li .btn {
    background: var(--hover);
  }
  /* The controls of Discord as they should end up. */
  .sample {
    display: flex;
    align-items: center;
    gap: 7px;
    flex: none;
    max-width: 150px;
    font-size: 13px;
    font-weight: 600;
  }
  .radio i {
    width: 18px;
    height: 18px;
    border: 5px solid var(--accent);
    border-radius: 50%;
  }
  .flip {
    width: 44px;
    height: 26px;
    padding: 3px;
    border-radius: 99px;
    background: var(--hover);
  }
  .flip i {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--faint);
  }
  .choice {
    padding: 6px 10px;
    border-radius: 10px;
    background: var(--hover);
  }
  .note {
    margin: 14px 2px 0;
    font-size: 13px;
    line-height: 1.45;
    color: var(--dim);
  }
  .last .note {
    margin-top: 0;
  }
  .last {
    margin-top: 10px;
  }
  .spinner {
    flex: none;
    width: 22px;
    height: 22px;
    border: 3px solid var(--hover);
    border-top-color: var(--text);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
</style>
