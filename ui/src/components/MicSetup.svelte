<script lang="ts">
  // Choosing the microphone and how sounds get into it. Shared by settings and the welcome tour.
  import type { AppError, MicCheck } from "../lib/api";
  import { call } from "../lib/bridge";
  import { t, type Key } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { app, attempt, saveSettings } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Select from "./Select.svelte";

  let { choose = true }: { choose?: boolean } = $props();
  let working = $state(false);
  let checking = $state(false);
  /** What came out of the last connection or test. */
  let outcome = $state<MicCheck | "declined" | "incompatible" | null>(null);

  const inputs = $derived([
    { value: null as string | null, label: t("audio.systemDefault") },
    ...app.devices.inputs.map((device) => ({ value: device.id as string | null, label: device.name })),
  ]);
  const cables = $derived(app.devices.outputs.filter((device) => device.isVirtual).map((device) => ({ value: device.id as string | null, label: device.name })));
  /** The one the app picks by itself until the user does. */
  const cable = $derived(app.settings.virtualOutput ?? (cables.find((item) => item.label.includes("Yapdeck")) ?? cables[0])?.value ?? null);
  const microphone = $derived(app.devices.inputs.find((device) => (app.settings.input ? device.id === app.settings.input : device.isDefault))?.name ?? t("audio.systemDefault"));

  const MAKERS: Partial<Record<typeof app.platform, { name: string; about: Key; url: string; color: string }[]>> = {
    windows: [
      { name: "VB-CABLE", about: "cable.recommended", url: "https://vb-audio.com/Cable/", color: PALETTE[4] },
      { name: "Voicemeeter", about: "cable.voicemeeter", url: "https://vb-audio.com/Voicemeeter/", color: PALETTE[7] },
    ],
    macos: [{ name: "BlackHole", about: "cable.blackhole", url: "https://existential.audio/blackhole/", color: PALETTE[8] }],
  };
  const makers = $derived(MAKERS[app.platform] ?? []);
  const route = $derived(app.settings.route);
  const ready = $derived(app.mic.attached && !app.mic.outdated);

  // A result says nothing about another microphone.
  $effect(() => {
    void app.settings.input;
    outcome = null;
  });

  async function connect(attach: boolean) {
    working = true;
    outcome = null;
    try {
      app.mic = await call(attach ? "attach_mic" : "detach_mic");
      if (attach) outcome = "works";
    } catch (error) {
      const { kind } = error as AppError;
      if (kind === "declined" || kind === "incompatible") outcome = kind;
      else await attempt(Promise.reject(error));
    }
    working = false;
  }

  async function check() {
    checking = true;
    outcome = null;
    outcome = (await attempt(call("check_mic"))) ?? null;
    checking = false;
  }
</script>

{#if choose}
  <Select label={t("audio.microphone")} value={app.settings.input} options={inputs} onchange={(input) => saveSettings({ input })} />
{/if}

<div class="ways" role="radiogroup" aria-label={t("audio.route")}>
  {#if app.mic.supported}
    <button role="radio" aria-checked={route === "direct"} onclick={() => saveSettings({ route: "direct" })}>
      <strong>{t("route.direct")}</strong><small>{t("route.directAbout")}</small>
    </button>
  {/if}
  <button role="radio" aria-checked={route === "virtual"} onclick={() => saveSettings({ route: "virtual" })}>
    <strong>{t("route.virtual")}</strong><small>{t("route.virtualAbout")}</small>
  </button>
  <button role="radio" aria-checked={route === "off"} onclick={() => saveSettings({ route: "off" })}>
    <strong>{t("route.off")}</strong><small>{t("route.offAbout")}</small>
  </button>
</div>

{#if route === "direct"}
  <div class={["card", { ready }]}>
    {#if outcome === "incompatible"}
      <div class="status">
        <span class="badge"><Icon name="warning" size={20} /></span>
        <p class="grow">{t("connect.incompatible")}</p>
        <button class="btn main" onclick={() => saveSettings({ route: "virtual" })}>{t("connect.useVirtual")}</button>
      </div>
    {:else}
      <div class="status">
        <span class="badge"><Icon name={ready ? "check" : "mic"} size={20} /></span>
        <div class="grow">
          <strong>{ready ? t("connect.ready") : app.mic.outdated ? t("connect.outdated") : t("connect.needed")}</strong>
          <small>{working ? t("connect.working") : ready ? t("connect.readyAbout") : outcome === "declined" ? t("connect.declined") : t("connect.about")}</small>
        </div>
        {#if working}
          <span class="spinner"></span>
        {:else if ready}
          <div class="buttons">
            <button class="btn small bare" onclick={() => (app.sheet = { type: "heard" })}>{t("connect.notHeard")}</button>
            <button class="btn small" disabled={checking} onclick={check}>{checking ? t("connect.checking") : t("connect.check")}</button>
            <button class="btn small bare" disabled={checking} onclick={() => connect(false)}>{t("connect.remove")}</button>
          </div>
        {:else}
          <button class="btn main" onclick={() => connect(true)}>{t("connect.button")}</button>
        {/if}
      </div>
      <div role="status">
        {#if ready && outcome === "works"}
          <p class="result good"><Icon name="check" />{t("connect.works", { name: microphone })}</p>
        {:else if ready && outcome === "partly"}
          <p class="result"><Icon name="warning" /><span class="grow">{t("connect.partly")}</span><button class="btn small main" onclick={() => (app.sheet = { type: "heard" })}>{t("connect.howTo")}</button></p>
        {:else if ready && outcome === "ignored"}
          <p class="result"><Icon name="warning" /><span class="grow">{t("connect.ignored")}</span><button class="btn small main" onclick={() => connect(true)}>{t("connect.repair")}</button></p>
        {:else if ready && outcome === "closed"}
          <p class="result"><Icon name="warning" />{t("connect.closed")}</p>
        {/if}
      </div>
    {/if}
  </div>
{:else if route === "virtual" && app.platform === "linux"}
  <p class="note">{t("cable.pickOwn")}</p>
{:else if route === "virtual" && app.platform === "macos" && (ready || !cables.length || app.mic.outdated)}
  <div class={["card status", { ready }]}>
    <span class="badge"><Icon name={ready ? "check" : "mic"} size={20} /></span>
    <div class="grow">
      <strong>{ready ? t("connect.ready") : t("cable.install")}</strong>
      <small>{ready ? t("cable.pickOwn") : outcome === "declined" ? t("cable.declined") : t("cable.installAbout")}</small>
    </div>
    {#if working}
      <span class="dim">{t("connect.working")}</span>
    {:else if ready}
      <button class="btn small" onclick={() => connect(false)}>{t("connect.remove")}</button>
    {:else}
      <button class="btn main" onclick={() => connect(true)}>{t("connect.button")}</button>
    {/if}
  </div>
{:else if route === "virtual"}
  {#if cables.length}
    <Select label={t("audio.cable")} value={cable} options={cables} onchange={(virtualOutput) => saveSettings({ virtualOutput })} />
    <p class="note">{t("route.pickCable")}</p>
  {:else}
    <div class="card status">
      <span class="badge"><Icon name="warning" size={20} /></span>
      <div class="grow"><strong>{t("cable.missing")}</strong><small>{t("cable.about")}</small></div>
    </div>
  {/if}
{/if}

{#if route === "virtual" && makers.length}
  <div class="makers">
    <strong>{t("cable.more")}</strong>
    {#each makers as maker (maker.name)}
      <div class="status">
        <span class="badge" style:background={maker.color}><Icon name="wave" size={20} /></span>
        <div class="grow"><strong>{maker.name}</strong><small>{t(maker.about)}</small></div>
        <button class="btn small" aria-label="{t('cable.get')}: {maker.name}" onclick={() => attempt(call("open_url", { url: maker.url }))}><Icon name="external" size={16} />{t("cable.get")}</button>
      </div>
    {/each}
    {#if app.platform === "windows"}<p class="note">{t("cable.after")}</p>{/if}
  </div>
{/if}

<style>
  .ways {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
    gap: 8px;
  }
  .ways button {
    display: grid;
    align-content: start;
    gap: 3px;
    padding: 14px 16px;
    border-radius: 16px;
    background: var(--raised);
  }
  .ways button:hover {
    background: var(--hover);
  }
  .ways button[aria-checked="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
  small {
    font-size: 13px;
    line-height: 1.35;
    opacity: 0.7;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
  }
  .status .grow {
    flex: 1 1 200px;
  }
  .card,
  .makers {
    padding: 14px 16px;
    border-radius: 16px;
    background: var(--raised);
  }
  .makers {
    display: grid;
    gap: 14px;
  }
  .card .btn:not(.main, .bare),
  .makers .btn {
    background: var(--hover);
  }
  .buttons {
    display: flex;
    flex: none;
    gap: 4px;
  }
  .result {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 12px;
    padding: 10px 12px;
    border-radius: 11px;
    background: color-mix(in srgb, #ffcb4a 16%, transparent);
    font-size: 13px;
    line-height: 1.4;
  }
  .result.good {
    background: color-mix(in srgb, #82da88 18%, transparent);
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
  .status strong,
  .status small {
    display: block;
  }
  .badge {
    display: grid;
    place-items: center;
    flex: none;
    width: 42px;
    height: 42px;
    border-radius: 13px;
    background: #ffcb4a;
    color: var(--ink);
  }
  .ready .badge {
    background: #82da88;
  }
  .note {
    font-size: 13px;
    color: var(--dim);
  }
</style>
