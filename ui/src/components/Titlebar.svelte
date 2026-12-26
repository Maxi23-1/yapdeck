<script lang="ts">
  import { windowAction } from "../lib/bridge";
  import { t, type Key } from "../lib/i18n.svelte";
  import { app, type Page } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Logo from "./Logo.svelte";

  let { bare = false }: { bare?: boolean } = $props();

  const TABS: [Page, Key][] = [
    ["sounds", "tab.sounds"],
    ["voices", "tab.voices"],
    ["discover", "tab.discover"],
  ];
</script>

<header class={{ mac: app.platform === "macos" }} data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region><Logo size={26} /></div>
  {#if !bare}
    <nav>
      {#each TABS as [page, key] (page)}
        <button aria-current={app.page === page ? "page" : undefined} onclick={() => (app.page = page)}>{t(key)}</button>
      {/each}
    </nav>
  {/if}
  <div class="grow" data-tauri-drag-region></div>
  {#if !bare}
    {#if app.update}
      <button class="btn small" onclick={() => ((app.settingsSection = "about"), (app.page = "settings"))}>
        <Icon name="download" size={16} />{t("update.ready")}
      </button>
    {/if}
    <button class={["tool", { on: app.page === "settings" }]} aria-label={t("tab.settings")} title={t("tab.settings")} onclick={() => (app.page = "settings")}>
      <Icon name="sliders" size={19} />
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
  .tool {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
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
</style>
