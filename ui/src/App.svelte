<script lang="ts">
  import { onMount } from "svelte";
  import AddSheet from "./components/AddSheet.svelte";
  import CollectionSheet from "./components/CollectionSheet.svelte";
  import Dock from "./components/Dock.svelte";
  import Editor from "./components/Editor.svelte";
  import HeardSheet from "./components/HeardSheet.svelte";
  import HotkeySheet from "./components/HotkeySheet.svelte";
  import Icon from "./components/Icon.svelte";
  import ImportSheet from "./components/ImportSheet.svelte";
  import MenuHost from "./components/MenuHost.svelte";
  import Titlebar from "./components/Titlebar.svelte";
  import ToolsSheet from "./components/ToolsSheet.svelte";
  import UpdateSheet from "./components/UpdateSheet.svelte";
  import Toasts from "./components/Toasts.svelte";
  import PackSheet from "./components/PackSheet.svelte";
  import PlaylistSheet from "./components/PlaylistSheet.svelte";
  import QueuePanel from "./components/QueuePanel.svelte";
  import { call, listen, onFileDrop } from "./lib/bridge";
  import { t } from "./lib/i18n.svelte";
  import { isDraggingOut } from "./lib/drag";
  import { openPaths } from "./lib/paths";
  import { queue } from "./lib/queue.svelte";
  import { app } from "./lib/state.svelte";
  import Discover from "./views/Discover.svelte";
  import Mixer from "./views/Mixer.svelte";
  import Settings from "./views/Settings.svelte";
  import Sounds from "./views/Sounds.svelte";
  import Voices from "./views/Voices.svelte";
  import Welcome from "./views/Welcome.svelte";

  let dropping = $state(false);
  const close = () => (app.sheet = null);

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
  <Welcome />
{:else}
  <div class="app">
    <Titlebar />
    <main>
      {#if app.page === "sounds"}<Sounds />
      {:else if app.page === "editor"}{#await import("./studio/StudioPage.svelte") then { default: StudioPage }}<StudioPage />{/await}
      {:else if app.page === "voices"}<Voices />
      {:else if app.page === "mixer"}<Mixer />
      {:else if app.page === "discover"}<Discover />
      {:else}<Settings />{/if}
    </main>
    {#if queue.open}<QueuePanel />{/if}
    <Dock />
  </div>
{/if}

{#if app.sheet}
  {#key app.sheet}
    {#if app.sheet.type === "edit" && app.byId.has(app.sheet.sound)}<Editor sound={app.byId.get(app.sheet.sound)} onclose={close} />
    {:else if app.sheet.type === "draft"}<Editor draft={app.sheet.draft} onclose={close} />
    {:else if app.sheet.type === "import"}<ImportSheet link={app.sheet.source} title={app.sheet.source.title} onclose={close} />
    {:else if app.sheet.type === "files"}<ImportSheet files={app.sheet.files} title={app.sheet.title} onclose={close} />
    {:else if app.sheet.type === "collection"}<CollectionSheet collection={app.sheet.collection} adding={app.sheet.adding} onclose={close} />
    {:else if app.sheet.type === "playlist"}<PlaylistSheet playlist={app.sheet.playlist} adding={app.sheet.adding} onclose={close} />
    {:else if app.sheet.type === "pack"}<PackSheet path={app.sheet.path} pack={app.sheet.pack} onclose={close} />
    {:else if app.sheet.type === "add"}<AddSheet onclose={close} />
    {:else if app.sheet.type === "hotkey" && app.byId.has(app.sheet.sound)}<HotkeySheet sound={app.byId.get(app.sheet.sound)!} onclose={close} />
    {:else if app.sheet.type === "tools"}<ToolsSheet retry={app.sheet.retry} onclose={close} />
    {:else if app.sheet.type === "heard"}<HeardSheet onclose={close} />
    {:else if app.sheet.type === "update"}<UpdateSheet onclose={close} />{/if}
  {/key}
{/if}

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
