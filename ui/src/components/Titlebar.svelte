<script lang="ts">
  import { windowAction } from "../lib/bridge";
  import { untrack } from "svelte";
  import { language, t, type Key } from "../lib/i18n.svelte";
  import { news } from "../dj/news.svelte";
  import { app, type Page } from "../lib/state.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Logo from "./Logo.svelte";

  let { bare = false }: { bare?: boolean } = $props();

  const TABS: [Page, Key, IconName][] = [
    ["sounds", "tab.sounds", "pads"],
    ["editor", "tab.editor", "tracks"],
    ["voices", "tab.voices", "face"],
    ["mixer", "tab.mixer", "faders"],
    ["discover", "tab.discover", "compass"],
    ["dj", "tab.dj", "dj"],
  ];

  const alert = $derived(app.mixer.micMuted ? "var(--bad)" : app.mixer.sharing.length ? "var(--good)" : null);

  /** A mashup is being made, or is ready and was not seen yet. */
  const mashup = $derived(news.state.making ? "making" : news.fresh ? "ready" : null);

  /** How many names there is room for, which depends on the language as much as on the window. */
  let names = $state<"all" | "current" | "none">("all");
  let bar = $state<HTMLElement | null>(null);

  function fit() {
    if (!bar || bare) return;
    for (const option of ["all", "current", "none"] as const) {
      bar.dataset.names = names = option;
      if (bar.scrollWidth <= bar.clientWidth) return;
    }
  }

  // Runs before the window is painted, so the names are never seen coming and going.
  $effect(() => {
    if (!bar) return;
    void [language(), app.page, app.update];
    untrack(fit);
  });
  $effect(() => {
    if (!bar) return;
    const watcher = new ResizeObserver(fit);
    watcher.observe(bar);
    document.fonts.ready.then(fit);
    return () => watcher.disconnect();
  });
</script>

<header bind:this={bar} class={{ mac: app.platform === "macos" }} data-names={names} data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region><Logo size={26} /></div>
  {#if !bare}
    <nav>
      {#each TABS as [page, key, icon] (page)}
        <button aria-current={app.page === page ? "page" : undefined} aria-label={page === "dj" && mashup ? `${t(key)}, ${t(mashup === "making" ? "dj.mash.isMaking" : "dj.mash.ready")}` : t(key)} title={names === "all" ? undefined : t(key)} onclick={() => (app.page = page)}>
          <Icon name={icon} size={19} /><span class="name">{t(key)}</span>{#if page === "mixer" && alert}<i style:background={alert}></i>{/if}{#if page === "dj" && mashup}<i class={mashup}></i>{/if}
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
    <button class={["tool", { on: app.page === "settings" }]} aria-current={app.page === "settings" ? "page" : undefined} aria-label={t("tab.settings")} title={names === "all" ? undefined : t("tab.settings")} onclick={() => (app.page = "settings")}>
      <Icon name="sliders" size={19} /><span class="name">{t("tab.settings")}</span>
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
    flex: none;
    gap: 2px;
  }
  nav button {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    white-space: nowrap;
    height: 36px;
    padding: 0 14px 0 11px;
    border-radius: 11px;
    font-size: 15px;
    font-weight: 620;
    color: var(--dim);
    transition: color 0.12s, background 0.12s;
  }
  :global([dir="rtl"]) nav button {
    padding: 0 11px 0 14px;
  }
  [data-names="current"] button:not([aria-current]) > .name,
  [data-names="none"] .name {
    display: none;
  }
  [data-names="current"] nav button:not([aria-current]),
  [data-names="none"] nav button,
  [data-names="current"] .tool:not([aria-current]),
  [data-names="none"] .tool {
    justify-content: center;
    width: 42px;
    padding: 0;
  }
  nav button:hover {
    color: var(--text);
  }
  nav button[aria-current] {
    color: var(--text);
    background: var(--raised);
  }
  nav button[aria-current] :global(svg) {
    fill: var(--accent);
  }
  :global([data-theme="dark"]) nav button[aria-current] :global(svg) {
    fill: color-mix(in srgb, var(--accent) 32%, transparent);
    stroke: var(--accent);
  }
  nav i {
    position: absolute;
    top: 6px;
    inset-inline-end: 5px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .ready {
    background: var(--good);
  }
  .making {
    background: var(--accent);
    animation: making 0.7s ease-in-out infinite alternate;
  }
  @keyframes making {
    to {
      opacity: 0.3;
      transform: scale(0.7);
    }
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
      gap: 7px;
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
