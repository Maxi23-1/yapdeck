<script lang="ts">
  // The dialog on top, if any. Loaded with the first one that opens.
  import { app } from "../lib/state.svelte";
  import AddSheet from "./AddSheet.svelte";
  import CollectionSheet from "./CollectionSheet.svelte";
  import Editor from "./Editor.svelte";
  import HeardSheet from "./HeardSheet.svelte";
  import HotkeySheet from "./HotkeySheet.svelte";
  import ImportSheet from "./ImportSheet.svelte";
  import PackSheet from "./PackSheet.svelte";
  import PlaylistSheet from "./PlaylistSheet.svelte";
  import ToolsSheet from "./ToolsSheet.svelte";
  import UpdateSheet from "./UpdateSheet.svelte";

  const close = () => (app.sheet = null);
</script>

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
