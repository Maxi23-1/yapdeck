<script lang="ts">
  import type { Collection, Id, PlayMode, Sound } from "../lib/api";
  import { call, pickSavePath } from "../lib/bridge";
  import { number, t, tn, type Key } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { PALETTE } from "../lib/palette";
  import { app, attempt, deleteSounds, patchSound, press, saveSettings } from "../lib/state.svelte";
  import Grid from "../components/Grid.svelte";
  import Icon from "../components/Icon.svelte";
  import Pad from "../components/Pad.svelte";
  import SoundPanel from "../components/SoundPanel.svelte";

  type Shelf = "all" | "favorites" | "unsorted" | Id;
  type Order = "added" | "title" | "plays" | "recent" | "duration";

  let shelf = $state<Shelf>("all");
  let query = $state("");
  let order = $state<Order>("added");
  let selected = $state.raw<Set<Id>>(new Set());
  let anchor: Id | null = null;
  let opened = $state<Id | null>(null);
  let search = $state<HTMLInputElement | null>(null);

  const SIZES = { small: [138, 80], medium: [166, 118], large: [224, 162] } as const;
  const list = $derived(app.settings.padStyle === "list");
  const size = $derived(SIZES[app.settings.padSize]);
  const collection = $derived(app.collectionById.get(shelf) ?? null);

  const plain = (text: string) => text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
  const words = $derived(plain(query).split(/\s+/).filter(Boolean));

  const compare: Record<Order, (a: Sound, b: Sound) => number> = {
    added: (a, b) => b.added - a.added,
    title: (a, b) => a.title.localeCompare(b.title),
    plays: (a, b) => b.plays - a.plays,
    recent: (a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0),
    duration: (a, b) => a.duration - b.duration,
  };

  const shown = $derived.by(() => {
    const found = app.sounds.filter((sound) => {
      // Searching looks everywhere, whatever shelf is open.
      if (words.length) {
        const text = plain(sound.title);
        return words.every((word) => text.includes(word));
      }
      if (shelf === "all") return true;
      if (shelf === "favorites") return sound.favorite;
      if (shelf === "unsorted") return sound.collections.length === 0;
      return sound.collections.includes(shelf);
    });
    return found.sort(compare[order]);
  });

  const counts = $derived.by(() => {
    const map = new Map<Shelf, number>([["all", app.sounds.length], ["favorites", 0], ["unsorted", 0]]);
    const add = (key: Shelf) => map.set(key, (map.get(key) ?? 0) + 1);
    for (const sound of app.sounds) {
      if (sound.favorite) add("favorites");
      if (!sound.collections.length) add("unsorted");
      sound.collections.forEach(add);
    }
    return map;
  });

  const title = $derived(
    words.length
      ? t("sounds.results")
      : (collection?.name ??
          t(shelf === "favorites" ? "sounds.favorites" : shelf === "unsorted" ? "sounds.unsorted" : "sounds.all")),
  );

  function select(sound: Sound, event: MouseEvent) {
    const next = new Set(selected);
    if (event.shiftKey && anchor) {
      const ids = shown.map((item) => item.id);
      const [from, to] = [ids.indexOf(anchor), ids.indexOf(sound.id)].sort((a, b) => a - b);
      ids.slice(Math.max(0, from), to + 1).forEach((id) => next.add(id));
    } else {
      next.has(sound.id) ? next.delete(sound.id) : next.add(sound.id);
      anchor = sound.id;
    }
    selected = next;
  }

  const clear = () => (selected = new Set());

  function removal(ids: Id[]) {
    clear();
    if (opened && ids.includes(opened)) opened = null;
    deleteSounds(ids, tn("sounds.deleted", ids.length));
  }

  async function assign(ids: Id[], to: Collection, on: boolean) {
    const touched = new Set(ids);
    app.sounds = app.sounds.map((sound) => {
      if (!touched.has(sound.id)) return sound;
      const rest = sound.collections.filter((id) => id !== to.id);
      return { ...sound, collections: on ? [...rest, to.id] : rest };
    });
    await attempt(call("assign", { ids, collection: to.id, on }));
  }

  async function exportSounds(ids: Id[]) {
    const one = ids.length === 1 ? app.byId.get(ids[0]) : null;
    const path = await pickSavePath(one?.title ?? "yapdeck-sounds", one ? "mp3" : "zip");
    if (path) await attempt(call("export_sounds", { ids, path }));
  }

  function collectionItems(ids: Id[]): MenuItem[] {
    const sounds = ids.map((id) => app.byId.get(id)).filter((sound) => !!sound);
    return [
      ...app.collections.map((item) => {
        const inside = sounds.every((sound) => sound.collections.includes(item.id));
        return {
          label: item.name,
          dot: PALETTE[item.color],
          checked: inside,
          stay: true,
          run: () => assign(ids, item, !inside),
        };
      }),
      {
        label: t("collection.new"),
        icon: "plus" as const,
        divided: app.collections.length > 0,
        run: () => (app.sheet = { type: "collection", collection: null, adding: ids }),
      },
    ];
  }

  /** Takes sounds out of the collection on screen, or out of the only one they are in. */
  function removalItems(sounds: Sound[]): MenuItem[] {
    const only = sounds.length === 1 && sounds[0].collections.length === 1 ? app.collectionById.get(sounds[0].collections[0]) : null;
    const from = collection ?? only;
    if (!from || !sounds.some((sound) => sound.collections.includes(from.id))) return [];
    return [{ label: t("collection.remove", { name: from.name }), icon: "folderOut", run: () => assign(sounds.map((sound) => sound.id), from, false) }];
  }

  const MODES: [PlayMode, Key][] = [
    ["restart", "mode.restart"],
    ["toggle", "mode.toggle"],
    ["overlap", "mode.overlap"],
    ["hold", "mode.hold"],
    ["loop", "mode.loop"],
  ];

  function soundMenu(sound: Sound): MenuItem[] {
    const now = app.byId.get(sound.id) ?? sound;
    if (selected.size > 1 && selected.has(sound.id)) return selectionMenu();
    return [
      { label: t("action.edit"), icon: "pencil", run: () => (opened = sound.id) },
      { label: t("sound.trim"), icon: "scissors", run: () => (app.sheet = { type: "edit", sound: sound.id }) },
      {
        label: now.favorite ? t("sound.unfavorite") : t("sound.favorite"),
        icon: now.favorite ? "heartFull" : "heart",
        run: () => patchSound(sound.id, { favorite: !now.favorite }),
      },
      { label: t("sound.collections"), icon: "folder", items: () => collectionItems([sound.id]) },
      ...removalItems([now]),
      {
        label: t("sound.mode"),
        icon: "loop",
        items: MODES.map(([mode, key]) => ({
          label: t(key),
          checked: (now.mode ?? app.settings.defaultMode) === mode,
          run: () => patchSound(sound.id, { mode }),
        })),
      },
      { label: t("action.export"), icon: "upload", divided: true, run: () => exportSounds([sound.id]) },
      { label: t("sound.reveal"), icon: "external", run: () => attempt(call("reveal_sound", { id: sound.id })) },
      { label: t("action.delete"), icon: "trash", danger: true, divided: true, run: () => removal([sound.id]) },
    ];
  }

  function selectionMenu(): MenuItem[] {
    const ids = [...selected];
    return [
      { label: t("sound.collections"), icon: "folder", items: () => collectionItems(ids) },
      ...removalItems(ids.map((id) => app.byId.get(id)).filter((sound) => !!sound)),
      { label: t("sound.favorite"), icon: "heart", run: () => attempt(call("update_sounds", { ids, patch: { favorite: true } })) },
      { label: t("action.export"), icon: "upload", run: () => exportSounds(ids) },
      { label: t("action.delete"), icon: "trash", danger: true, divided: true, run: () => removal(ids) },
    ];
  }

  function shelfMenu(item: Collection): MenuItem[] {
    return [
      { label: t("action.edit"), icon: "pencil", run: () => (app.sheet = { type: "collection", collection: item }) },
      { label: t("collection.random"), icon: "shuffle", run: () => attempt(call("play_random", { collection: item.id })) },
      {
        label: t("collection.delete"),
        icon: "trash",
        danger: true,
        divided: true,
        run: async () => {
          if (shelf === item.id) shelf = "all";
          await attempt(call("delete_collection", { id: item.id }));
        },
      },
    ];
  }

  function viewMenu(): MenuItem[] {
    const { padSize, padStyle } = app.settings;
    return [
      ...(["tile", "wave", "list"] as const).map((style) => ({
        label: t(`pads.${style}`),
        icon: ({ tile: "grid", wave: "wave", list: "list" } as const)[style],
        checked: padStyle === style,
        stay: true,
        run: () => saveSettings({ padStyle: style }),
      })),
      ...(["small", "medium", "large"] as const).map((step, at) => ({
        label: t(`pads.${step}`),
        divided: at === 0,
        checked: padSize === step,
        stay: true,
        run: () => saveSettings({ padSize: step }),
      })),
    ];
  }

  const ORDERS: [Order, Key][] = [
    ["added", "sort.added"],
    ["title", "sort.title"],
    ["plays", "sort.plays"],
    ["recent", "sort.recent"],
    ["duration", "sort.duration"],
  ];

  // Dragging pads onto a collection. The system's own drag and drop is taken by dropped files.
  let drag = $state<{ ids: Id[]; x: number; y: number; over: Id | null } | null>(null);

  function grab(sound: Sound, start: PointerEvent) {
    const ids = selected.has(sound.id) ? [...selected] : [sound.id];
    const move = (event: PointerEvent) => {
      if (!drag && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < 9) return;
      const target = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-shelf]");
      drag = { ids, x: event.clientX, y: event.clientY, over: target?.dataset.shelf ?? null };
    };
    const end = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      if (!drag) return;
      // The pad under the pointer must not play when the drag ends on it.
      addEventListener("click", (event) => event.stopPropagation(), { capture: true, once: true });
      setTimeout(() => (drag = null));
      const to = app.collectionById.get(drag.over ?? "");
      if (to) assign(drag.ids, to, true);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
  }

  function onkeydown(event: KeyboardEvent) {
    const typing = (event.target as HTMLElement).closest?.("input, textarea, dialog, [role=menu]");
    if (event.key === "Escape") {
      if (selected.size) clear();
      else if (query) query = "";
      else if (!typing) opened = null;
      return;
    }
    if (typing || app.sheet) return;
    if ((event.ctrlKey || event.metaKey) && event.code === "KeyA") {
      event.preventDefault();
      selected = new Set(shown.map((sound) => sound.id));
    } else if ((event.ctrlKey || event.metaKey) && event.code === "KeyF") {
      event.preventDefault();
      search?.focus();
    } else if (event.key === "Delete" && selected.size) {
      removal([...selected]);
    } else if (event.key.length === 1 && event.key !== " " && !event.ctrlKey && !event.altKey && !event.metaKey) {
      // Start typing anywhere to search.
      search?.focus();
    }
  }
</script>

<svelte:window {onkeydown} />

{#snippet shelfButton(id: Shelf, name: string, emoji: string | null, color: string | null)}
  <button
    class={["shelf", { over: drag?.over === id }]}
   
    aria-current={shelf === id && !words.length ? "true" : undefined}
    data-shelf={app.collectionById.has(id) ? id : undefined}
    onclick={() => ((shelf = id), (query = ""), clear())}
    oncontextmenu={(event) => {
      const item = app.collectionById.get(id);
      if (item) openMenu(event, () => shelfMenu(item), true);
    }}
  >
    <span class="mark" style:background={color}>
      {#if emoji}{emoji}{:else if id === "favorites"}<Icon name="heartFull" size={15} />{:else if id === "all"}<Icon name="grid" size={15} />{:else if id === "unsorted"}<Icon name="folder" size={15} />{/if}
    </span>
    <span class="grow clip" dir="auto">{name}</span>
    <span class="count num">{number(counts.get(id) ?? 0)}</span>
  </button>
{/snippet}

<div class="page">
  <aside>
    {@render shelfButton("all", t("sounds.all"), null, null)}
    {@render shelfButton("favorites", t("sounds.favorites"), null, null)}
    {#if app.collections.length && counts.get("unsorted")}
      {@render shelfButton("unsorted", t("sounds.unsorted"), null, null)}
    {/if}
    <div class="gap"></div>
    {#each app.collections as item (item.id)}
      {@render shelfButton(item.id, item.name, item.emoji, PALETTE[item.color])}
    {/each}
    <button class="shelf new" onclick={() => (app.sheet = { type: "collection", collection: null })}>
      <span class="mark"><Icon name="plus" size={16} /></span>{t("collection.new")}
    </button>
  </aside>

  <section>
    <div class="top">
      <label class="find">
        <Icon name="search" />
        <input
          bind:this={search}
          bind:value={query}
          placeholder={t("sounds.search")}
          aria-label={t("sounds.search")}
          spellcheck="false"
          onkeydown={(event) => {
            if (event.key === "Enter" && shown[0]) press(shown[0]);
          }}
        />
        {#if query}<button aria-label={t("action.clear")} onclick={() => (query = "")}><Icon name="close" size={16} /></button>{/if}
      </label>
      <button class="btn icon" aria-label={t("sounds.random")} title={t("sounds.random")} disabled={!app.sounds.length} onclick={() => attempt(call("play_random", { collection: collection?.id ?? null }))}>
        <Icon name="shuffle" />
      </button>
      <button class="btn icon" aria-label={t("sort.label")} title={t("sort.label")} onclick={(event) => openMenu(event, () => ORDERS.map(([value, key]) => ({ label: t(key), checked: order === value, run: () => (order = value) })))}>
        <Icon name="sort" />
      </button>
      <button class="btn icon" aria-label={t("pads.view")} title={t("pads.view")} onclick={(event) => openMenu(event, viewMenu)}>
        <Icon name={list ? "list" : "grid"} />
      </button>
      <button class="btn main" onclick={() => (app.sheet = { type: "add" })}><Icon name="plus" />{t("sounds.add")}</button>
    </div>

    {#if shown.length}
      <Grid items={shown} minWidth={list ? 9999 : size[0]} height={list ? 52 : size[1]} gap={list ? 6 : 12}>
        {#snippet header()}
          <div class="heading">
            <h1 class="clip" dir="auto">{title}</h1>
            <span class="dim num">{tn("sounds.count", shown.length)}</span>
          </div>
        {/snippet}
        {#snippet item(sound: Sound)}
          <Pad
            {sound}
            selected={selected.has(sound.id) || opened === sound.id}
            onselect={(event) => select(sound, event)}
            onmenu={(event, atPointer) => openMenu(event, () => soundMenu(sound), atPointer)}
            ongrab={(event) => grab(sound, event)}
          />
        {/snippet}
      </Grid>
    {:else}
      <div class="empty">
        {#if words.length}
          <h1>{t("empty.search", { query })}</h1>
          <p class="dim">{t("empty.searchHint")}</p>
          <button class="btn main" onclick={() => (app.page = "discover")}><Icon name="search" />{t("empty.lookOnline")}</button>
        {:else if app.sounds.length}
          <h1>{t("empty.shelf")}</h1>
          <p class="dim">{t("empty.shelfHint")}</p>
        {:else}
          <div class="ghosts" aria-hidden="true">
            {#each [5, 0, 2, 6, 8, 3] as color, at (at)}<i style:background={PALETTE[color]} style:--at={at}></i>{/each}
          </div>
          <h1>{t("empty.library")}</h1>
          <p class="dim">{t("empty.libraryHint")}</p>
          <div class="row">
            <button class="btn main big" onclick={() => (app.page = "discover")}>{t("empty.find")}</button>
            <button class="btn big" onclick={() => (app.sheet = { type: "add" })}>{t("sounds.add")}</button>
          </div>
        {/if}
      </div>
    {/if}

    {#if selected.size}
      <div class="selection">
        <strong>{tn("sounds.selected", selected.size)}</strong>
        <button class="btn small" onclick={(event) => openMenu(event, () => collectionItems([...selected]))}><Icon name="folder" size={16} />{t("sound.collections")}</button>
        <button class="btn small" onclick={() => exportSounds([...selected])}><Icon name="upload" size={16} />{t("action.export")}</button>
        <button class="btn small" onclick={() => removal([...selected])}><Icon name="trash" size={16} />{t("action.delete")}</button>
        <button class="btn icon small" aria-label={t("action.clear")} onclick={clear}><Icon name="close" size={16} /></button>
      </div>
    {/if}
  </section>

  {#if opened && app.byId.has(opened)}
    {#key opened}
      <SoundPanel sound={app.byId.get(opened)!} onclose={() => (opened = null)} ondelete={(id) => removal([id])} />
    {/key}
  {/if}
</div>

{#if drag}
  <div class="drag" style:left="{drag.x}px" style:top="{drag.y}px">
    {drag.ids.length === 1 ? app.byId.get(drag.ids[0])?.title : tn("sounds.selected", drag.ids.length)}
  </div>
{/if}

<style>
  .page {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  aside {
    flex: none;
    width: 214px;
    padding: 6px 6px 16px 12px;
    overflow-y: auto;
  }
  .shelf {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 42px;
    padding: 0 12px 0 7px;
    border-radius: 13px;
    color: var(--dim);
    font-weight: 580;
  }
  .shelf:hover {
    color: var(--text);
  }
  .shelf[aria-current] {
    background: var(--raised);
    color: var(--text);
  }
  .over {
    background: var(--accent);
    color: var(--ink);
  }
  .mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 29px;
    height: 29px;
    border-radius: 9px;
    font-size: 15px;
    background: var(--pane);
  }
  .shelf[aria-current] .mark:not([style*="background"]) {
    background: var(--hover);
  }
  .count {
    font-size: 12.5px;
    color: var(--faint);
  }
  .gap {
    height: 14px;
  }
  .new {
    color: var(--faint);
  }
  section {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .top {
    display: flex;
    gap: 8px;
    padding: 6px 24px 12px;
  }
  .find {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 38px;
    padding: 0 12px;
    border-radius: 11px;
    background: var(--pane);
    color: var(--dim);
    min-width: 0;
  }
  .find:focus-within {
    background: var(--raised);
    color: var(--text);
  }
  .find input {
    flex: 1;
    min-width: 0;
    height: 100%;
    border: 0;
    background: none;
    outline: none;
    color: var(--text);
    user-select: text;
  }
  .find input::placeholder {
    color: var(--dim);
  }
  .heading {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 8px 0 16px;
  }
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 0 40px 60px;
    text-align: center;
  }
  .empty p {
    max-width: 44ch;
    margin-bottom: 10px;
  }
  .ghosts {
    display: grid;
    grid-template-columns: repeat(3, 74px);
    gap: 10px;
    margin-bottom: 20px;
  }
  .ghosts i {
    height: 54px;
    border-radius: 15px;
    box-shadow: inset 0 1.5px 0 rgb(255 255 255 / 0.36), inset 0 -3px 0 rgb(0 0 0 / 0.11);
    animation: rise 0.5s var(--ease) calc(var(--at) * 60ms) backwards;
  }
  .selection {
    position: absolute;
    bottom: 14px;
    inset-inline: 0;
    margin: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    width: max-content;
    max-width: calc(100% - 32px);
    padding: 8px 8px 8px 18px;
    border-radius: 16px;
    background: var(--raised);
    box-shadow: var(--shadow);
    animation: rise 0.2s var(--ease);
  }
  .selection strong {
    margin-inline-end: 8px;
  }
  .selection .btn {
    background: var(--hover);
  }
  .drag {
    position: fixed;
    z-index: 99;
    max-width: 220px;
    padding: 9px 14px;
    border-radius: 12px;
    background: var(--solid);
    color: var(--on-solid);
    font-weight: 640;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transform: translate(12px, 12px) rotate(-2deg);
    pointer-events: none;
    box-shadow: var(--shadow);
  }
</style>
