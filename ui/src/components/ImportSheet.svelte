<script lang="ts">
  // Choosing what to bring in from a playlist, a folder or another soundboard, then doing it.
  import type { ClipEdit, Id, ImportItem, LinkImport, LocalFile } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, maybe, t, tn } from "../lib/i18n.svelte";
  import { app, attempt, describe } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Select from "./Select.svelte";
  import Toggle from "./Toggle.svelte";
  import ToolsCard from "./ToolsCard.svelte";

  let { link, files, title, onclose }: { link?: LinkImport; files?: LocalFile[]; title: string; onclose: () => void } = $props();

  interface Row {
    title: string;
    detail: string;
    duration: number | null;
    category: string | null;
    on: boolean;
  }

  // The sheet is rebuilt for every import, so its input never changes under it.
  // svelte-ignore state_referenced_locally
  let rows = $state<Row[]>(
    link
      ? link.tracks.map((track) => ({ title: track.title, detail: track.artist ?? "", duration: track.duration, category: null, on: true }))
      : files!.map((file) => ({ title: file.title, detail: file.category ?? "", duration: null, category: file.category, on: true })),
  );
  let query = $state("");
  let into = $state<string>("new");
  let effect = $state<string | null>(null);
  let longest = $state<number>(0);
  let keepHotkeys = $state(true);
  let job = $state<Id | null>(null);
  let needsTools = $state(false);
  let items: ImportItem[] = [];
  /** Collections made for this import. */
  let made: Id[] = [];

  // svelte-ignore state_referenced_locally
  const categories = new Set(files?.map((file) => file.category).filter(Boolean));
  // svelte-ignore state_referenced_locally
  const hasHotkeys = !!files?.some((file) => file.hotkey);
  if (categories.size) into = "keep";

  const shown = $derived(
    rows.map((row, index) => ({ row, index })).filter(({ row }) => `${row.title} ${row.detail}`.toLowerCase().includes(query.trim().toLowerCase())),
  );
  const chosen = $derived(rows.filter((row) => row.on).length);
  const allOn = $derived(shown.length > 0 && shown.every(({ row }) => row.on));
  const progress = $derived(job && app.imports?.job === job ? app.imports : null);
  const matched = $derived(!!link?.tracks.some((track) => !track.hit));

  const places = $derived([
    ...(categories.size ? [{ value: "keep", label: t("import.keepFolders") }] : []),
    { value: "new", label: t("import.newCollection", { name: title }) },
    { value: "none", label: t("import.noCollection") },
    ...app.collections.map((item) => ({ value: item.id, label: item.name })),
  ]);
  const effects = $derived([
    { value: null as string | null, label: t("editor.original") },
    ...app.clipPresets.map((item) => ({ value: item.id as string | null, label: maybe(`clip.${item.id}`, item.name) })),
  ]);
  const lengths = $derived([
    { value: 0, label: t("import.full") },
    ...[5, 10, 15, 30, 60].map((value) => ({ value, label: t("import.first", { seconds: value }) })),
  ]);

  async function begin() {
    if (link) {
      const tools = await call("tools_status").catch(() => null);
      const usesTools = link.tracks.some((track) => !track.hit || ["youtube", "soundcloud"].includes(track.hit.source));
      if (usesTools && tools && !tools.ready) {
        needsTools = true;
        return;
      }
    }
    needsTools = false;

    const collections = new Map<string, Id>(app.collections.map((item) => [item.name, item.id]));
    const collection = async (name: string) => {
      if (!collections.has(name)) {
        const { id } = await call("create_collection", { name, color: collections.size % 12, emoji: null });
        collections.set(name, id);
        made.push(id);
      }
      return collections.get(name)!;
    };

    const preset = app.clipPresets.find((item) => item.id === effect)?.edit;
    const edit: ClipEdit | null =
      preset || longest
        ? { ...(preset ?? { start: 0, end: null, fade_in: 0, fade_out: 0, speed: 1, pitch: 0, reverse: false, effects: [] }), end: longest || null }
        : null;

    items = [];
    for (const [index, row] of rows.entries()) {
      if (!row.on) continue;
      const target =
        into === "keep" ? (row.category ? await collection(row.category) : null) : into === "new" ? await collection(title) : into === "none" ? null : into;
      const options = { title: row.title, collections: target ? [target] : [], edit };
      if (files) {
        const { path, hotkey, volume } = files[index];
        items.push({ type: "file", path, options: { ...options, hotkey: keepHotkeys ? hotkey : null, volume: volume ?? undefined } });
      } else {
        const track = link!.tracks[index];
        items.push(track.hit ? { type: "hit", hit: track.hit, options } : { type: "match", track, options });
      }
    }
    job = (await attempt(call("start_import", { items }))) ?? null;
  }

  async function retry() {
    const failed = new Set(progress!.failed.map((item) => item.title));
    items = items.filter((item) => failed.has(item.options.title!));
    job = (await attempt(call("start_import", { items }))) ?? null;
  }

  /** Leaves no empty collection behind when nothing could be added to it. */
  function close() {
    if (progress?.finished) {
      const empty = made.filter((id) => !app.sounds.some((sound) => sound.collections.includes(id)));
      empty.forEach((id) => call("delete_collection", { id }).catch(() => {}));
    }
    onclose();
  }
</script>

<Modal {title} width={760} tall={!progress} onclose={close}>
  {#if progress}
    <div class="progress">
      <h1>{progress.finished ? tn("import.done", progress.done - progress.failed.length) : t("import.working", { done: progress.done, total: progress.total })}</h1>
      <div class="bar"><i style:width="{(progress.done / Math.max(1, progress.total)) * 100}%"></i></div>
      <p class="dim clip" dir="auto">{progress.finished ? "" : (progress.current ?? "")}</p>
      {#if progress.failed.length}
        <h2>{tn("import.failed", progress.failed.length)}</h2>
        <ul>
          {#each progress.failed as item, at (at)}<li><span class="clip" dir="auto">{item.title}</span><span class="dim small-text">{describe(item.error)}</span></li>{/each}
        </ul>
      {/if}
    </div>
  {:else if needsTools}
    <ToolsCard onready={begin} />
  {:else}
    <div class="sheet">
      <div class="settings">
        <div><span>{t("import.into")}</span><Select value={into} options={places} label={t("import.into")} onchange={(value) => (into = value)} /></div>
        <div><span>{t("import.length")}</span><Select value={longest} options={lengths} label={t("import.length")} onchange={(value) => (longest = value)} /></div>
        <div><span>{t("import.effect")}</span><Select value={effect} options={effects} label={t("import.effect")} onchange={(value) => (effect = value)} /></div>
      </div>
      {#if hasHotkeys}
        <div class="row"><Toggle on={keepHotkeys} label={t("import.hotkeys")} onchange={(on) => (keepHotkeys = on)} />{t("import.hotkeys")}</div>
      {/if}
      {#if matched}<p class="note"><Icon name="info" />{t("import.matched", { service: link!.service })}</p>{/if}
      {#if link?.truncated}<p class="note"><Icon name="warning" />{t("import.truncated", { service: link.service, count: link.tracks.length })}</p>{/if}

      <div class="row pickers">
        <button class="check" role="checkbox" aria-checked={allOn} aria-label={t("import.all")} onclick={() => { const on = !allOn; shown.forEach(({ index }) => (rows[index].on = on)); }}>
          {#if allOn}<Icon name="check" size={14} />{/if}
        </button>
        <input class="field" placeholder={t("import.filter")} aria-label={t("import.filter")} bind:value={query} />
      </div>
      <div class="list">
        {#each shown as { row, index } (index)}
          <div class="track">
            <button class="check" role="checkbox" aria-checked={row.on} aria-label={row.title} onclick={() => (rows[index].on = !row.on)}>
              {#if row.on}<Icon name="check" size={14} />{/if}
            </button>
            <input class="grow name" dir="auto" aria-label={t("sound.title")} bind:value={rows[index].title} />
            <span class="dim small-text clip detail" dir="auto">{row.detail}</span>
            {#if row.duration}<span class="dim small-text num">{clock(row.duration)}</span>{/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}

  {#snippet footer()}
    {#if progress && !progress.finished}
      <button class="btn bare" onclick={() => attempt(call("cancel_import", { job: job! }))}>{t("action.cancel")}</button>
      <button class="btn" onclick={onclose}>{t("import.background")}</button>
    {:else if progress}
      {#if progress.failed.length}<button class="btn" onclick={retry}>{t("action.retry")}</button>{/if}
      <button class="btn main" onclick={() => ((app.page = "sounds"), close())}>{t("import.show")}</button>
    {:else}
      <span class="dim grow">{t("import.chosen", { count: chosen, total: rows.length })}</span>
      <button class="btn bare" onclick={onclose}>{t("action.cancel")}</button>
      <button class="btn main" disabled={!chosen} onclick={begin}>{tn("import.start", chosen)}</button>
    {/if}
  {/snippet}
</Modal>

<style>
  .sheet {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .settings {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 12px;
  }
  .settings span {
    display: block;
    margin-bottom: 6px;
    font-size: 13px;
    font-weight: 600;
  }
  .note {
    display: flex;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 13px;
    background: var(--raised);
    color: var(--dim);
    font-size: 13.5px;
  }
  .pickers {
    position: sticky;
    top: -4px;
    z-index: 1;
    padding: 6px 12px 6px;
    margin: 0 -12px;
    background: var(--pane);
  }
  .check {
    display: grid;
    place-items: center;
    flex: none;
    width: 21px;
    height: 21px;
    border-radius: 7px;
    box-shadow: inset 0 0 0 2px var(--faint);
    color: var(--on-solid);
  }
  .check[aria-checked="true"] {
    background: var(--solid);
    box-shadow: none;
  }
  .track {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 44px;
    margin: 0 -12px;
    padding: 0 12px;
    border-radius: 11px;
    content-visibility: auto;
    contain-intrinsic-size: 700px 44px;
  }
  .track:hover {
    background: var(--raised);
  }
  .name {
    height: 32px;
    border: 0;
    background: none;
    font-weight: 570;
    outline: none;
    text-overflow: ellipsis;
    user-select: text;
  }
  .detail {
    max-width: 200px;
  }
  .progress {
    padding: 26px 0 10px;
  }
  .bar {
    height: 14px;
    margin: 22px 0 12px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transition: width 0.25s;
  }
  .progress h2 {
    margin: 26px 0 8px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: 18px;
    padding: 7px 0;
  }
  li .dim {
    flex: none;
  }
</style>
