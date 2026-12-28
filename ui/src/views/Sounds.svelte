<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { Collection, Id, PlayMode, Sound } from "../lib/api";
  import { call, pickSavePath } from "../lib/bridge";
  import { number, t, tn, type Key } from "../lib/i18n.svelte";
  import { dragOut, isOutside } from "../lib/drag";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { keyLabel } from "../lib/keys";
  import { PALETTE } from "../lib/palette";
  import { openPaths } from "../lib/paths";
  import { addToQueue, aimDrop, dropSounds, playlistMenu, queue, queueItems } from "../lib/queue.svelte";
  import { app, attempt, deleteSounds, describe, dismiss, openEditor, patchSound, press, saveSettings, toast, toasts } from "../lib/state.svelte";
  import BulkPanel from "../components/BulkPanel.svelte";
  import Grid from "../components/Grid.svelte";
  import Icon from "../components/Icon.svelte";
  import Pad from "../components/Pad.svelte";
  import PlaylistView from "../components/PlaylistView.svelte";
  import SelectionBar, { type BarAction } from "../components/SelectionBar.svelte";
  import SoundPanel from "../components/SoundPanel.svelte";

  type Shelf = "all" | "favorites" | "unsorted" | Id;
  type Order = "added" | "title" | "plays" | "recent" | "duration";

  // It may have been deleted while another page was open.
  const shelf = $derived<Shelf>(["favorites", "unsorted"].includes(app.shelf) || app.collectionById.has(app.shelf) ? app.shelf : "all");
  let query = $state("");
  let order = $state<Order>("added");
  let selected = $state.raw<Set<Id>>(new Set());
  /** Switched on from the toolbar. Choosing any sound has the same effect. */
  let choosing = $state(false);
  /** The panel for the selected sounds was asked for. It stays until it is closed. */
  let editing = $state(false);
  let anchor: Id | null = null;
  let opened = $state<Id | null>(null);
  let search = $state<HTMLInputElement | null>(null);
  let section = $state<HTMLElement | null>(null);

  const picked = $derived(selected.size ? app.sounds.filter((sound) => selected.has(sound.id)) : []);
  const ids = $derived(picked.map((sound) => sound.id));
  const selecting = $derived(choosing || picked.length > 0);
  const panel = $derived(editing && picked.length ? "bulk" : opened && app.byId.has(opened) ? "sound" : null);

  const SIZES = { small: [138, 80], medium: [166, 118], large: [224, 162] } as const;
  const list = $derived(app.settings.padStyle === "list");
  const size = $derived(SIZES[app.settings.padSize]);
  const cell = $derived(list ? { width: 9999, height: 52, gap: 6 } : { width: size[0], height: size[1], gap: 12 });
  const collection = $derived(app.collectionById.get(shelf) ?? null);
  const playlist = $derived(app.playlists.find((item) => item.id === app.shelf) ?? null);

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
    // A playlist has an order of its own and may repeat a sound, so it is not made of pads.
    if (playlist && !words.length) return [];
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

  const everything = $derived(selecting && shown.every((sound) => selected.has(sound.id)));

  /** The panel of one sound becomes that of all the selected ones, so that nothing moves. */
  function gather() {
    if (panel === "sound") editing = true;
    opened = null;
  }

  function select(sound: Sound, event: MouseEvent) {
    const first = !selecting;
    gather();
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
    if (!next.size) editing = false;
    if (first) uncover(sound.id);
  }

  const still = () => app.settings.reduceMotion || matchMedia("(prefers-reduced-motion: reduce)").matches;

  /** The bar floats over the lowest pads. If the one that was just chosen is below it, it makes way. */
  function uncover(id: Id) {
    tick().then(() => {
      const bar = section?.querySelector("[data-selection-bar]")?.getBoundingClientRect();
      const pad = section?.querySelector(`[data-sound="${CSS.escape(id)}"]`)?.getBoundingClientRect();
      if (!bar || !pad || pad.right < bar.left || pad.left > bar.right) return;
      const over = pad.bottom + 12 - bar.top;
      if (over > 0) section?.querySelector(".scroller")?.scrollBy({ top: over, behavior: still() ? "auto" : "smooth" });
    });
  }

  const clear = () => ((selected = new Set()), (editing = false));
  const selectAll = () => (gather(), (selected = new Set([...selected, ...shown.map((sound) => sound.id)])));

  function leave() {
    choosing = false;
    clear();
  }

  function open(id: Id) {
    leave();
    opened = id;
  }

  // A side panel leaves room for fewer columns, which moves every sound to another row. The one in
  // use stays where it was, so that the next click does not land on a different sound, and the others
  // glide to their new places.
  $effect.pre(() => {
    void (panel !== null);
    untrack(() => {
      const scroller = section?.querySelector<HTMLElement>(".scroller");
      const sizer = scroller?.querySelector<HTMLElement>(".sizer");
      if (!scroller || !sizer) return;
      const { top, bottom } = scroller.getBoundingClientRect();
      const visible = [...scroller.querySelectorAll<HTMLElement>("[data-sound]")].filter((pad) => {
        const box = pad.getBoundingClientRect();
        return box.top >= top && box.bottom <= bottom;
      });
      const used = opened ?? anchor;
      const pad = visible.find((item) => item.dataset.sound === used) ?? visible[0];
      if (!pad) return;
      const before = pad.getBoundingClientRect().top;
      const places = new Map(visible.map((item) => [item.dataset.sound, item.getBoundingClientRect()]));
      const at = shown.findIndex((sound) => sound.id === pad.dataset.sound);
      tick().then(() => {
        // Its first call comes right after the one that gives the grid its new width, before painting.
        const watcher = new ResizeObserver(() => {
          watcher.disconnect();
          const columns = Math.max(1, Math.floor((sizer.clientWidth + cell.gap) / (cell.width + cell.gap)));
          const now = sizer.getBoundingClientRect().top + Math.floor(at / columns) * (cell.height + cell.gap);
          scroller.scrollTop += now - before;
          if (!still()) glide(scroller, places);
        });
        watcher.observe(sizer);
      });
    });
  });

  function glide(scroller: HTMLElement, from: Map<string | undefined, DOMRect>) {
    for (const pad of scroller.querySelectorAll<HTMLElement>("[data-sound]")) {
      const [old, now] = [from.get(pad.dataset.sound), pad.getBoundingClientRect()];
      const start = old ? { transform: `translate(${old.left - now.left}px, ${old.top - now.top}px)` } : { opacity: 0 };
      pad.animate([start, {}], { duration: 280, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
    }
  }

  /** One change for many sounds, with a way back to what each of them had. */
  async function change(ids: Id[], patch: Partial<Sound>, undoable = true) {
    const keys = Object.keys(patch) as (keyof Sound)[];
    const wanted = new Set(ids);
    const old = new Map<Id, Partial<Sound>>();
    for (const sound of app.sounds) {
      if (!wanted.has(sound.id) || keys.every((key) => sound[key] === patch[key])) continue;
      old.set(sound.id, Object.fromEntries(keys.map((key) => [key, sound[key]])));
    }
    if (!old.size) return;
    app.sounds = app.sounds.map((sound) => (old.has(sound.id) ? { ...sound, ...patch } : sound));
    try {
      await call("update_sounds", { ids: [...old.keys()], patch });
    } catch (error) {
      app.sounds = app.sounds.map((sound) => ({ ...sound, ...old.get(sound.id) }));
      toast(describe(error), { tone: "bad" });
      return;
    }
    if (lastChange) dismiss(lastChange);
    if (!undoable) return;
    const undo = async () => {
      const groups = new Map<string, Id[]>();
      for (const [id, was] of old) {
        const key = JSON.stringify(was);
        if (!groups.has(key)) groups.set(key, []);
        groups.get(key)!.push(id);
      }
      for (const [before, members] of groups) await change(members, JSON.parse(before), false);
    };
    toast(tn("sounds.changed", old.size), { action: { label: t("action.undo"), run: undo } });
    lastChange = toasts.at(-1)?.id ?? null;
  }
  /** The message about the last change. The next one takes its place. */
  let lastChange: number | null = null;

  async function duplicate(ids: Id[]) {
    const copies = await attempt(call("duplicate_sounds", { ids }));
    if (!copies?.length) return;
    if (copies.length === 1) return open(copies[0].id);
    opened = null;
    anchor = copies[0].id;
    selected = new Set(copies.map((copy) => copy.id));
  }

  function removal(ids: Id[]) {
    leave();
    if (opened && ids.includes(opened)) opened = null;
    deleteSounds(ids, tn("sounds.deleted", ids.length));
  }

  async function assign(ids: Id[], to: Collection, on: boolean) {
    const touched = new Set(ids);
    const before = new Map<Id, Id[]>();
    app.sounds = app.sounds.map((sound) => {
      if (!touched.has(sound.id)) return sound;
      before.set(sound.id, sound.collections);
      const rest = sound.collections.filter((id) => id !== to.id);
      return { ...sound, collections: on ? [...rest, to.id] : rest };
    });
    try {
      await call("assign", { ids, collection: to.id, on });
    } catch (error) {
      app.sounds = app.sounds.map((sound) => (before.has(sound.id) ? { ...sound, collections: before.get(sound.id)! } : sound));
      toast(describe(error), { tone: "bad" });
    }
  }

  async function exportSounds(ids: Id[]) {
    const one = ids.length === 1 ? app.byId.get(ids[0]) : null;
    const path = await pickSavePath(one?.title ?? "yapdeck-sounds", one ? "mp3" : "zip");
    if (path) await attempt(call("export_sounds", { ids, path }));
  }

  /** As files, to be pasted into any other program. */
  async function copyFiles(ids: Id[]) {
    if (await attempt(call("copy_sounds", { ids }).then(() => true))) toast(tn("sound.copied", ids.length));
  }

  async function restore(sound: Sound) {
    if (await attempt(call("restore_original", { id: sound.id }))) toast(t("sound.restored", { title: sound.title }));
  }

  async function share(item: Collection) {
    const path = await pickSavePath(item.name.replace(/[<>:"/\\|?*]/g, "_"), "yappack");
    if (path && (await attempt(call("share_sounds", { ids: [], collection: item.id, path }).then(() => true)))) toast(t("share.done"));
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

  function takeOut(ids: Id[], from: Collection) {
    // They are about to leave the screen, and nobody should change what they cannot see.
    if (from === collection && selected.has(ids[0])) leave();
    assign(ids, from, false);
  }

  /** Takes sounds out of the collection on screen, or out of the only one they are in. */
  function removalItems(sounds: Sound[]): MenuItem[] {
    const only = sounds.length === 1 && sounds[0].collections.length === 1 ? app.collectionById.get(sounds[0].collections[0]) : null;
    const from = collection ?? only;
    if (!from || !sounds.some((sound) => sound.collections.includes(from.id))) return [];
    return [{ label: t("collection.remove", { name: from.name }), icon: "folderOut", run: () => takeOut(sounds.map((sound) => sound.id), from) }];
  }

  const MODES: [PlayMode, Key][] = [
    ["restart", "mode.restart"],
    ["toggle", "mode.toggle"],
    ["overlap", "mode.overlap"],
    ["hold", "mode.hold"],
    ["loop", "mode.loop"],
  ];

  const TARGETS: [Sound["target"], Key][] = [
    [null, "target.both"],
    ["others", "target.others"],
    ["me", "target.me"],
  ];

  function colorItems(sounds: Sound[], pick: (color: number | null) => void): MenuItem[] {
    const isAll = (color: number | null) => sounds.every((sound) => sound.color === color);
    return [
      { label: t("sound.autoColor"), checked: isAll(null), run: () => pick(null) },
      ...PALETTE.map((dot, at) => ({
        label: t("sound.colorNumber", { number: at + 1 }),
        dot,
        swatch: true,
        checked: isAll(at),
        run: () => pick(at),
      })),
    ];
  }

  function soundMenu(sound: Sound): MenuItem[] {
    const now = app.byId.get(sound.id) ?? sound;
    if (picked.length > 1 && selected.has(sound.id)) return selectionMenu();
    return [
      { label: t("action.edit"), icon: "pencil", run: () => open(sound.id) },
      {
        label: t(now.hotkey ? "sound.changeHotkey" : "sound.addHotkey"),
        icon: "keyboard",
        note: now.hotkey ? keyLabel(now.hotkey) : undefined,
        run: () => (app.sheet = { type: "hotkey", sound: sound.id }),
      },
      { label: t("sound.openEditor"), icon: "wave", run: () => openEditor(sound.id) },
      { label: t("sound.trim"), icon: "scissors", run: () => (app.sheet = { type: "edit", sound: sound.id }) },
      {
        label: now.favorite ? t("sound.unfavorite") : t("sound.favorite"),
        icon: now.favorite ? "heartFull" : "heart",
        run: () => patchSound(sound.id, { favorite: !now.favorite }),
      },
      { label: t("sound.duplicate"), icon: "copy", run: () => duplicate([sound.id]) },
      ...queueItems([sound.id], true),
      { label: t("sound.collections"), icon: "folder", divided: true, items: () => collectionItems([sound.id]) },
      ...removalItems([now]),
      { label: t("sound.color"), icon: "palette", items: colorItems([now], (color) => patchSound(sound.id, { color })) },
      {
        label: t("sound.mode"),
        icon: "loop",
        items: MODES.map(([mode, key]) => ({
          label: t(key),
          checked: (now.mode ?? app.settings.defaultMode) === mode,
          run: () => patchSound(sound.id, { mode }),
        })),
      },
      ...(now.before ? [{ label: t("sound.restore"), icon: "reset" as const, run: () => restore(now) }] : []),
      { label: t("sound.copyFile"), icon: "copy", divided: true, note: "Ctrl C", run: () => copyFiles([sound.id]) },
      { label: t("action.export"), icon: "upload", run: () => exportSounds([sound.id]) },
      { label: t("sound.reveal"), icon: "external", run: () => attempt(call("reveal_sound", { id: sound.id })) },
      { label: t("action.delete"), icon: "trash", danger: true, divided: true, run: () => removal([sound.id]) },
    ];
  }

  function selectionMenu(): MenuItem[] {
    const loved = picked.every((sound) => sound.favorite);
    return [
      ...queueItems(ids),
      { label: t("sound.collections"), icon: "folder", divided: true, items: () => collectionItems(ids) },
      ...removalItems(picked),
      { label: t("sound.color"), icon: "palette", items: colorItems(picked, (color) => change(ids, { color })) },
      {
        label: t("sound.mode"),
        icon: "loop",
        items: MODES.map(([mode, key]) => ({
          label: t(key),
          checked: picked.every((sound) => (sound.mode ?? app.settings.defaultMode) === mode),
          run: () => change(ids, { mode }),
        })),
      },
      {
        label: t("sound.target"),
        icon: "headphones",
        items: TARGETS.map(([target, key]) => ({
          label: t(key),
          checked: picked.every((sound) => sound.target === target),
          run: () => change(ids, { target }),
        })),
      },
      {
        label: loved ? t("sound.unfavorite") : t("sound.favorite"),
        icon: loved ? "heartFull" : "heart",
        run: () => change(ids, { favorite: !loved }),
      },
      { label: t("sound.duplicate"), icon: "copy", divided: true, run: () => duplicate(ids) },
      { label: t("sound.copyFile"), icon: "copy", note: "Ctrl C", run: () => copyFiles(ids) },
      { label: t("action.export"), icon: "upload", run: () => exportSounds(ids) },
      ...(picked.some((sound) => sound.hotkey) ? [{ label: t("bulk.removeHotkeys"), icon: "keyboard" as const, run: () => change(ids, { hotkey: null }) }] : []),
      { label: t("action.delete"), icon: "trash", danger: true, divided: true, run: () => removal(ids) },
    ];
  }

  const actions = $derived.by((): BarAction[] => {
    const loved = picked.every((sound) => sound.favorite);
    return [
      { label: t("queue.add"), icon: "queueAdd", run: () => addToQueue(ids) },
      { label: t("sound.collections"), icon: "folder", menu: true, run: (event) => openMenu(event, () => collectionItems(ids)) },
      { label: t("bulk.favorite"), icon: loved ? "heartFull" : "heart", run: () => change(ids, { favorite: !loved }) },
      { label: t("sound.color"), icon: "palette", menu: true, run: (event) => openMenu(event, () => colorItems(picked, (color) => change(ids, { color }))) },
      { label: t("action.delete"), icon: "trash", danger: true, run: () => removal(ids) },
      {
        label: t("studio.moreActions"),
        icon: "more",
        menu: true,
        run: (event) => openMenu(event, () => [...(everything ? [] : [{ label: t("sounds.selectAll"), icon: "check" as const, run: selectAll }]), ...selectionMenu()]),
      },
    ];
  });

  function shelfMenu(item: Collection): MenuItem[] {
    // In the order they have on screen.
    const inside = app.sounds.filter((sound) => sound.collections.includes(item.id)).sort(compare[order]);
    return [
      ...(inside.length ? queueItems(inside.map((sound) => sound.id)) : []),
      { label: t("action.edit"), icon: "pencil", divided: inside.length > 0, run: () => (app.sheet = { type: "collection", collection: item }) },
      { label: t("collection.random"), icon: "shuffle", run: () => attempt(call("play_random", { collection: item.id })) },
      ...(counts.get(item.id) ? [{ label: t("collection.share"), icon: "share" as const, run: () => share(item) }] : []),
      {
        label: t("collection.delete"),
        icon: "trash",
        danger: true,
        divided: true,
        run: async () => {
          if (shelf === item.id) app.shelf = "all";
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
  let drag = $state.raw<{ ids: Id[]; x: number; y: number; over: Id | null } | null>(null);

  function grab(sound: Sound, start: PointerEvent) {
    const dragged = selected.has(sound.id) ? ids : [sound.id];
    const move = (event: PointerEvent) => {
      if (!drag && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < 9) return;
      if (isOutside(event)) {
        aimDrop(null);
        stop();
        return void dragOut(call("share_files", { ids: dragged }));
      }
      const under = document.elementFromPoint(event.clientX, event.clientY);
      const target = under?.closest<HTMLElement>("[data-shelf]");
      aimDrop(under);
      drag = { ids: dragged, x: event.clientX, y: event.clientY, over: target?.dataset.shelf ?? null };
    };
    const stop = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      setTimeout(() => (drag = null));
    };
    const end = () => {
      stop();
      if (!drag) return;
      // The pad under the pointer must not play when the drag ends on it.
      addEventListener("click", (event) => event.stopPropagation(), { capture: true, once: true });
      const to = app.collectionById.get(drag.over ?? "");
      if (to) assign(drag.ids, to, true);
      else dropSounds(drag.ids);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
  }

  function onkeydown(event: KeyboardEvent) {
    if (app.sheet) return;
    const typing = (event.target as HTMLElement).closest?.("input:not([type=range]), textarea, dialog, [role=menu]");
    if (event.key === "Escape") {
      if (panel === "bulk") editing = false;
      else if (selecting) leave();
      else if (query) query = "";
      else if (!typing) opened = null;
      return;
    }
    if (typing) return;
    if ((event.ctrlKey || event.metaKey) && event.code === "KeyA") {
      event.preventDefault();
      selectAll();
    } else if ((event.ctrlKey || event.metaKey) && event.code === "KeyC" && (ids.length || opened)) {
      event.preventDefault();
      copyFiles(ids.length ? ids : [opened!]);
    } else if ((event.ctrlKey || event.metaKey) && event.code === "KeyV") {
      event.preventDefault();
      call("studio_clipboard").then(({ files }) => void (files.length && openPaths(files))).catch(() => {});
    } else if ((event.ctrlKey || event.metaKey) && event.code === "KeyF") {
      event.preventDefault();
      search?.focus();
    } else if (event.key === "Delete" && picked.length) {
      removal(ids);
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
    aria-current={shelf === id && !playlist && !words.length ? "true" : undefined}
    data-shelf={app.collectionById.has(id) ? id : undefined}
    onclick={() => ((app.shelf = id), (query = ""), clear())}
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
    <h3>{t("playlist.title")}</h3>
    {#each app.playlists as item (item.id)}
      <button
        class={["shelf", { over: queue.drop && "playlist" in queue.drop && queue.drop.playlist === item.id }]}
        aria-current={playlist === item && !words.length ? "true" : undefined}
        data-playlist={item.id}
        onclick={() => ((app.shelf = item.id), (query = ""), (opened = null), leave())}
        oncontextmenu={(event) => openMenu(event, () => playlistMenu(item), true)}
      >
        <span class="mark" style:background={PALETTE[item.color % PALETTE.length]}>{#if item.emoji}{item.emoji}{:else}<Icon name="playlist" size={16} />{/if}</span>
        <span class="grow clip" dir="auto">{item.name}</span>
        <span class="count num">{number(item.sounds.filter((id) => app.byId.has(id)).length)}</span>
      </button>
    {/each}
    <button class="shelf new" onclick={() => (app.sheet = { type: "playlist", playlist: null })}>
      <span class="mark"><Icon name="plus" size={16} /></span>{t("playlist.new")}
    </button>
  </aside>

  <section bind:this={section}>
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
      <button
        class={["btn choose", { main: selecting }]}
        aria-label={t("sounds.select")}
        title={t("sounds.select")}
        aria-pressed={selecting}
        disabled={!shown.length && !selecting}
        onclick={() => (selecting ? leave() : ((opened = null), (choosing = true)))}
      >
        <span class="ring"><Icon name="check" size={13} /></span><span class="word">{t("sounds.select")}</span>
      </button>
      <button class="btn icon" aria-label={t("sort.label")} title={t("sort.label")} disabled={!!playlist && !words.length} onclick={(event) => openMenu(event, () => ORDERS.map(([value, key]) => ({ label: t(key), checked: order === value, run: () => (order = value) })))}>
        <Icon name="sort" />
      </button>
      <button class="btn icon" aria-label={t("pads.view")} title={t("pads.view")} disabled={!!playlist && !words.length} onclick={(event) => openMenu(event, viewMenu)}>
        <Icon name={list ? "list" : "grid"} />
      </button>
      <button class="btn main add" aria-label={t("sounds.add")} title={t("sounds.add")} onclick={() => (app.sheet = { type: "add" })}><Icon name="plus" /><span class="word">{t("sounds.add")}</span></button>
    </div>

    {#if playlist && !words.length}
      {#key playlist.id}<PlaylistView {playlist} {soundMenu} />{/key}
    {:else if shown.length}
      <Grid items={shown} minWidth={cell.width} height={cell.height} gap={cell.gap} room={64}>
        {#snippet header()}
          <div class="heading">
            <h1 class="clip" dir="auto">{title}</h1>
            <span class="dim num">{tn("sounds.count", shown.length)}</span>
            {#if collection && !words.length}
              <button class="btn small" title={t("collection.share")} onclick={() => share(collection)}><Icon name="share" size={16} />{t("share.action")}</button>
            {/if}
          </div>
        {/snippet}
        {#snippet item(sound: Sound)}
          <Pad
            {sound}
            selected={selected.has(sound.id)}
            {selecting}
            opened={panel === "sound" && opened === sound.id}
            onselect={(event) => select(sound, event)}
            oncheck={(event) => select(sound, event)}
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

    {#if selecting}
      <SelectionBar count={picked.length} {actions} all={everything} editing={panel === "bulk"} onall={selectAll} onedit={() => (editing = !editing)} onclose={leave} />
    {/if}
  </section>

  {#if panel === "bulk"}
    <BulkPanel
      sounds={picked}
      {collection}
      all={everything}
      onall={selectAll}
      onchange={(patch) => change(ids, patch)}
      onassign={(to, on) => assign(ids, to, on)}
      onnew={() => (app.sheet = { type: "collection", collection: null, adding: ids })}
      onduplicate={() => duplicate(ids)}
      onexport={() => exportSounds(ids)}
      onremove={() => collection && takeOut(ids, collection)}
      ondelete={() => removal(ids)}
      onclose={() => (editing = false)}
    />
  {:else if panel === "sound"}
    {#key opened}
      <SoundPanel sound={app.byId.get(opened!)!} onclose={() => (opened = null)} onduplicate={(id) => duplicate([id])} ondelete={(id) => removal([id])} />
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
  aside h3 {
    margin: 18px 0 6px 8px;
    font-size: 15px;
    font-weight: 700;
  }
  :global([dir="rtl"]) aside h3 {
    margin: 18px 8px 6px 0;
  }
  .mark[style*="background"] {
    color: var(--ink);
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
    container-type: inline-size;
  }
  .ring {
    display: grid;
    place-items: center;
    flex: none;
    width: 19px;
    height: 19px;
    border: 1.8px solid currentColor;
    border-radius: 50%;
  }
  .choose.main .ring {
    background: var(--on-solid);
    border-color: var(--on-solid);
    color: var(--solid);
  }
  /* Words give way before the search does. */
  @container (max-width: 780px) {
    .choose {
      flex: none;
      width: 38px;
      padding: 0;
    }
    .choose .word {
      display: none;
    }
  }
  @container (max-width: 520px) {
    .add {
      flex: none;
      width: 38px;
      padding: 0;
    }
    .add .word {
      display: none;
    }
    .top {
      gap: 6px;
    }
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
  .heading .btn {
    align-self: center;
    margin-inline-start: auto;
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
