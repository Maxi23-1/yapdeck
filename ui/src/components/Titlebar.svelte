<script lang="ts">
  import { windowAction } from "../lib/bridge";
  import { t, type Key } from "../lib/i18n.svelte";
  import { app, type Page } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";

  let { bare = false }: { bare?: boolean } = $props();

  const TABS: [Page, Key][] = [
    ["sounds", "tab.sounds"],
    ["editor", "tab.editor"],
    ["voices", "tab.voices"],
    ["mixer", "tab.mixer"],
    ["discover", "tab.discover"],
  ];

  const alert = $derived(app.mixer.micMuted ? "var(--bad)" : app.mixer.sharing.length ? "var(--good)" : null);
</script>

<header class={{ mac: app.platform === "macos" }} data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region><Logo size={26} /></div>
  {#if !bare}
    <nav>
      {#each TABS as [page, key] (page)}
        <button aria-current={app.page === page ? "page" : undefined} onclick={() => (app.page = page)}>
          {t(key)}{#if page === "mixer" && alert}<i style:background={alert}></i>{/if}
        </button>
      {/each}
    </nav>
  {/if}
  <div class="space" data-tauri-drag-region></div>
  {#if !bare}
    {#if app.update}
      <button class="btn small main update" title={t("update.ready")} onclick={() => (app.sheet = { type: "update" })}>
        <Icon name="download" size={16} /><span class="clip">{t("update.ready")}</span>
      </button>
    {/if}
    <button class={["tool", { on: app.page === "settings" }]} aria-current={app.page === "settings" ? "page" : undefined} onclick={() => (app.page = "settings")}>
      <Icon name="sliders" size={19} />{t("tab.settings")}
    </button>
  {/if}
  {#if app.platform !== "macos"}
    <div class="window">
      <button aria-label={t("window.minimize")} onclick={() => windowAction("minimize")}><Icon name="minimize" size={16} /></button>
      <button aria-label={t("window.maximize")} onclick={() => windowAction("toggleMaximize")}><Icon name="maximize" size={15} /></button>
      <button class="close" aria-label={t("window.close")} onclick={() => windowAction("close")}><Icon name="close" size={16} /></button>
    </div>
  {/if}
</header>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
    height: 54px;
    padding-inline-start: 18px;
  }
  /* Room for the system's own window buttons. */
  .mac {
    padding-inline: 84px 14px;
  }
  .brand {
    margin-inline-end: 14px;
  }
  .brand :global(*) {
    pointer-events: none;
  }
  nav {
    display: flex;
    gap: 2px;
  }
  nav button {
    position: relative;
    white-space: nowrap;
    height: 36px;
    padding: 0 14px;
    border-radius: 11px;
    font-size: 15px;
    font-weight: 620;
    color: var(--dim);
    transition: color 0.12s, background 0.12s;
  }
  nav button:hover {
    color: var(--text);
  }
  nav button[aria-current] {
    color: var(--text);
    background: var(--raised);
  }
  nav i {
    position: absolute;
    top: 6px;
    inset-inline-end: 5px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .space {
    flex: 1 0 12px;
    align-self: stretch;
  }
  .update {
    min-width: 32px;
  }
  .tool {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    height: 36px;
    padding: 0 13px 0 11px;
    font-weight: 600;
    border-radius: 11px;
    color: var(--dim);
  }
  .tool:hover,
  .tool.on {
    color: var(--text);
    background: var(--raised);
  }
  .window {
    display: flex;
    flex: none;
    margin-inline: 4px 10px;
  }
  .window button {
    display: grid;
    place-items: center;
    width: 38px;
    height: 36px;
    border-radius: 11px;
    color: var(--dim);
  }
  .window button:hover {
    background: var(--raised);
    color: var(--text);
  }
  .window .close:hover {
    background: #e5484d;
    color: #fff;
  }
  @media (max-width: 1020px) {
    header {
      gap: 4px;
    }
    .brand {
      margin-inline-end: 8px;
    }
    nav button {
      padding: 0 11px;
      font-size: 14px;
    }
    .tool {
      padding: 0 10px 0 8px;
      gap: 6px;
    }
    .window {
      margin-inline: 0 8px;
    }
    .window button {
      width: 34px;
    }
  }
</style>
