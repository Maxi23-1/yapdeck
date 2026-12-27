<script lang="ts">
  import { onMount } from "svelte";
  import Dock from "./components/Dock.svelte";
  import Icon from "./components/Icon.svelte";
  import MenuHost from "./components/MenuHost.svelte";
  import Tour from "./components/Tour.svelte";
  import Titlebar from "./components/Titlebar.svelte";
  import Toasts from "./components/Toasts.svelte";
  import { call, listen, onFileDrop } from "./lib/bridge";
  import { t } from "./lib/i18n.svelte";
  import { isDraggingOut } from "./lib/drag";
  import { openPaths } from "./lib/paths";
  import { queue } from "./lib/queue.svelte";
  import { app } from "./lib/state.svelte";
  import Sounds from "./views/Sounds.svelte";

  // Everything but the sounds is loaded when it is opened.
  const PAGES = {
    editor: () => import("./studio/StudioPage.svelte"),
    dj: () => import("./dj/DjPage.svelte"),
    voices: () => import("./views/Voices.svelte"),
    mixer: () => import("./views/Mixer.svelte"),
    discover: () => import("./views/Discover.svelte"),
    settings: () => import("./views/Settings.svelte"),
  };

  let dropping = $state(false);

  onMount(() => {
    onFileDrop((event) => {
      // Our own sounds, on their way to another program.
      if (isDraggingOut()) return;
      if (app.dropper && !app.sheet) return app.dropper(event);
      dropping = event.type === "over";
      if (event.type === "drop") openPaths(event.paths);
    });
    // Double-clicked in the system's file manager.
    const open = () => call("take_opened").then((paths) => void (paths.length && openPaths(paths))).catch(() => {});
    listen("opened", open).then(open);
  });
</script>

<svelte:window oncontextmenu={(event) => !(event.target instanceof HTMLInputElement) && event.preventDefault()} />

{#if !app.settings.onboarded}
  {#await import("./views/Welcome.svelte") then { default: Welcome }}<Welcome />{/await}
{:else}
  <div class="app">
    <Titlebar />
    <main>
      {#if app.page === "sounds"}<Sounds />
      {:else}{#await PAGES[app.page]() then { default: Page }}<Page />{/await}{/if}
    </main>
    {#if app.page !== "dj"}
      {#if queue.open}{#await import("./components/QueuePanel.svelte") then { default: QueuePanel }}<QueuePanel />{/await}{/if}
      <Dock />
    {/if}
  </div>
  {#if app.page !== "dj"}{#key app.page}<Tour page={app.page} />{/key}{/if}
{/if}

{#if app.sheet}{#await import("./components/Sheets.svelte") then { default: Sheets }}<Sheets />{/await}{/if}

{#if dropping}
  <div class="drop"><Icon name="download" size={46} /><h1>{t("add.dropHere")}</h1></div>
{/if}
<MenuHost />
<Toasts />

<style>
  .app {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  main {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .drop {
    position: fixed;
    inset: 12px;
    z-index: 95;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 14px;
    border-radius: 28px;
    background: var(--accent);
    color: var(--ink);
    animation: fade 0.12s;
    pointer-events: none;
  }
</style>
