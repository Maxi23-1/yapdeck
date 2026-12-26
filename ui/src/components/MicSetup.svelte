<script lang="ts">
  // Choosing the microphone and how sounds get into it. Shared by settings and the welcome tour.
  import { call } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { app, attempt, saveSettings } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Select from "./Select.svelte";

  let { choose = true }: { choose?: boolean } = $props();
  let working = $state(false);
  let declined = $state(false);

  const inputs = $derived([
    { value: null as string | null, label: t("audio.systemDefault") },
    ...app.devices.inputs.map((device) => ({ value: device.id as string | null, label: device.name })),
  ]);
  const cables = $derived(app.devices.outputs.filter((device) => device.isVirtual).map((device) => ({ value: device.id as string | null, label: device.name })));
  const route = $derived(app.settings.route);
  const ready = $derived(app.mic.attached && !app.mic.outdated);

  async function connect(attach: boolean) {
    working = true;
    declined = false;
    try {
      app.mic = await call(attach ? "attach_mic" : "detach_mic");
    } catch (error) {
      if ((error as { kind?: string }).kind === "declined") declined = true;
      else await attempt(Promise.reject(error));
    }
    working = false;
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
  <div class={["status", { ready }]}>
    <span class="badge"><Icon name={ready ? "check" : "mic"} size={20} /></span>
    <div class="grow">
      <strong>{ready ? t("connect.ready") : app.mic.outdated ? t("connect.outdated") : t("connect.needed")}</strong>
      <small>{ready ? t("connect.readyAbout") : declined ? t("connect.declined") : t("connect.about")}</small>
    </div>
    {#if working}
      <span class="dim">{t("connect.working")}</span>
    {:else if ready}
      <button class="btn small" onclick={() => connect(false)}>{t("connect.remove")}</button>
    {:else}
      <button class="btn main" onclick={() => connect(true)}>{t("connect.button")}</button>
    {/if}
  </div>
{:else if route === "virtual" && app.platform === "linux"}
  <p class="note">{t("cable.pickOwn")}</p>
{:else if route === "virtual" && app.platform === "macos" && (ready || !cables.length || app.mic.outdated)}
  <div class={["status", { ready }]}>
    <span class="badge"><Icon name={ready ? "check" : "mic"} size={20} /></span>
    <div class="grow">
      <strong>{ready ? t("connect.ready") : t("cable.install")}</strong>
      <small>{ready ? t("cable.pickOwn") : declined ? t("cable.declined") : t("cable.installAbout")}</small>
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
    <Select label={t("audio.cable")} value={app.settings.virtualOutput} options={cables} onchange={(virtualOutput) => saveSettings({ virtualOutput })} />
    <p class="note">{t("route.pickCable")}</p>
  {:else}
    <div class="status">
      <span class="badge"><Icon name="warning" size={20} /></span>
      <div class="grow"><strong>{t("cable.missing")}</strong><small>{t("cable.about")}</small></div>
      <button class="btn main" onclick={() => call("open_url", { url: "https://vb-audio.com/Cable/" })}>
        <Icon name="external" />{t("cable.get")}
      </button>
    </div>
  {/if}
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
    padding: 14px 16px;
    border-radius: 16px;
    background: var(--raised);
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
