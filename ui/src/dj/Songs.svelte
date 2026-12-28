<script lang="ts">
  // The songs, what fits the one that plays, and what comes next.
  import { SvelteSet } from "svelte/reactivity";
  import type { Id } from "../lib/api";
  import { call, pickFiles } from "../lib/bridge";
  import Icon from "../components/Icon.svelte";
  import { clock, number, t, tn } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { app, attempt, toast } from "../lib/state.svelte";
  import type { DjSong, Side } from "./api";
  import Seek from "../components/Seek.svelte";
  import { COLORS, LISTENED, act, added, decks, enqueue, hush, listenTo, load, setQueue } from "./decks.svelte";
  import { mash, put, toggle } from "./maker.svelte";
  import Online from "./Online.svelte";
  import { LETTERS, freeSide, keyColor, keyName, match, noteName, type Match } from "./rules";
  import SongDialogs from "./SongDialogs.svelte";
  import { songMenu } from "./songMenu.svelte";
  import { stems } from "./split.svelte";
  import Targets from "./Targets.svelte";

  let { raised = $bindable(false), onhide }: { raised?: boolean; onhide?: () => void } = $props();

  type Column = "title" | "bpm" | "key" | "duration" | "added" | "fits";
  let query = $state("");
  let order = $state<Column>("added");
  let backwards = $state(false);
  let online = $state(false);
  const chosen = new SvelteSet<Id>();

  const playing = $derived(decks.on[decks.front]);
  const deck = $derived(decks.state.decks[decks.front]);
  /** What the others are compared with: the song that plays, or the one that waits for a partner. */
  const partner = $derived(decks.mashing ? decks.byId.get(mash.songs[0] ?? "") : playing);
  const pace = $derived(decks.mashing ? { bpm: partner?.bpm ?? 0, tempo: 1, semitones: 0 } : deck);
  const fits = $derived(new Map(decks.songs.map((song) => [song.id, match(song, partner, pace)])));
  const RANK: Record<Match, number> = { great: 0, good: 1, far: 2 };

  const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
  const rows = $derived.by(() => {
    const words = plain(query).split(/\s+/).filter(Boolean);
    const found = decks.songs.filter((song) => words.every((word) => plain(`${song.title} ${song.artist ?? ""}`).includes(word)));
    const value = (song: DjSong): number | string => {
      if (order === "title") return plain(song.title);
      if (order === "key") return song.key ? Number.parseInt(keyName(song.key)) + (song.key.minor ? 0 : 0.5) : 99;
      if (order === "added") return -song.added;
      if (order === "fits") return RANK[fits.get(song.id) ?? "far"];
      return song[order];
    };
    found.sort((a, b) => {
      const [x, y] = [value(a), value(b)];
      const way = typeof x === "string" ? x.localeCompare(y as string) : x - (y as number);
      return backwards ? -way : way;
    });
    return found;
  });

  const queued = $derived(decks.queue.map((id) => decks.byId.get(id)).filter((song): song is DjSong => !!song));
  const auto = $derived(decks.state.auto);

  const sounding = $derived(app.playingBySound.get(LISTENED));
  let began = false;
  $effect(() => {
    if (sounding) began = true;
    // It is over.
    else if (began) [began, decks.heard] = [false, null];
  });
  $effect(() => hush);

  function sort(column: Column) {
    if (order === column) backwards = !backwards;
    else [order, backwards] = [column, false];
  }

  async function addFiles(folder: boolean) {
    const picked = await pickFiles({ folder, many: !folder, filters: folder ? undefined : [{ name: t("dj.audio"), extensions: ["mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "aiff", "aif", "webm", "mp4"] }] });
    if (picked.length) take(picked);
  }

  /** Files or folders, picked or dropped. */
  export async function take(paths: string[]) {
    const files = await attempt(call("scan_paths", { paths }));
    if (!files) return;
    const songs = await attempt(call("dj_add_files", { paths: files.map((file) => file.path) }));
    if (songs) report(songs);
  }

  function report(songs: DjSong[]) {
    added(songs);
    toast(songs.length ? tn("dj.added", songs.length) : t("dj.noneAdded"));
  }

  async function addSounds() {
    const ids = app.sounds.filter((sound) => sound.duration >= 45).map((sound) => sound.id);
    const songs = await attempt(call("dj_add_sounds", { ids }));
    if (songs) report(songs);
  }

  const addMenu = (): MenuItem[] => [
    { label: t("dj.addFiles"), icon: "plus", run: () => addFiles(false) },
    { label: t("dj.addFolder"), icon: "folder", run: () => addFiles(true) },
    { label: t("dj.addSounds"), icon: "grid", run: addSounds },
    { label: t("dj.addOnline"), icon: "search", run: () => (online = true) },
  ];

  const selection = (id: Id) => (chosen.has(id) ? rows.map((row) => row.id).filter((id) => chosen.has(id)) : [id]);

  /** Of the song at the pointer, or of all that were chosen. */
  function menuOf(event: MouseEvent, song: DjSong, atPointer: boolean) {
    if (!chosen.has(song.id)) {
      chosen.clear();
      decks.picked = song.id;
    }
    openMenu(event, () => songMenu(selection(song.id)), atPointer);
  }

  // Dragging to a deck or into the queue

  function grab(event: PointerEvent, song: DjSong) {
    if (event.button !== 0 || (event.target as HTMLElement).closest("button")) return;
    const from = { x: event.clientX, y: event.clientY };
    const move = (event: PointerEvent) => {
      if (!decks.dragged && Math.hypot(event.clientX - from.x, event.clientY - from.y) < 6) return;
      const target = document.elementFromPoint(event.clientX, event.clientY);
      const place = target?.closest<HTMLElement>("[data-deck], [data-queue]");
      // The waves lie under their lanes, which let the pointer through.
      const lanes = [...document.querySelectorAll<HTMLElement>(".lane[data-deck]")];
      const lane = lanes.find((lane) => {
        const box = lane.getBoundingClientRect();
        return event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom;
      });
      const deck = place?.dataset.deck ?? lane?.dataset.deck;
      const over = deck !== undefined ? (Number(deck) as Side) : place ? "queue" : null;
      decks.dragged = { id: song.id, title: song.title, x: event.clientX, y: event.clientY, over };
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
      const over = decks.dragged?.over;
      decks.dragged = null;
      if (over === "queue") enqueue(selection(song.id));
      else if (typeof over === "number") decks.mashing ? put(song.id, over) : load(over, song.id);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
  }

  function pick(event: MouseEvent, song: DjSong) {
    if (event.ctrlKey || event.metaKey) {
      if (!chosen.delete(song.id)) chosen.add(song.id);
    } else if (event.shiftKey && decks.picked) {
      const ids = rows.map((row) => row.id);
      const [a, b] = [ids.indexOf(decks.picked), ids.indexOf(song.id)].sort((a, b) => a - b);
      ids.slice(Math.max(0, a), b + 1).forEach((id) => chosen.add(id));
      return;
    } else {
      chosen.clear();
      if (decks.mashing) toggle(song.id);
    }
    decks.picked = song.id;
  }

  function keys(event: KeyboardEvent) {
    const song = decks.picked && decks.byId.get(decks.picked);
    if (song && decks.mashing && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      return toggle(song.id);
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const at = rows.findIndex((row) => row.id === decks.picked);
    const next = rows[Math.min(rows.length - 1, Math.max(0, at + step))];
    if (!next) return;
    decks.picked = next.id;
    document.getElementById(`dj-${next.id}`)?.scrollIntoView({ block: "nearest" });
  }

  // The queue

  async function arrange() {
    const ids = await attempt(call("dj_arrange", { ids: decks.queue }));
    if (ids) setQueue(ids);
  }

  function shift(at: number, by: number) {
    const queue = [...decks.queue];
    const [id] = queue.splice(at, 1);
    queue.splice(at + by, 0, id);
    setQueue(queue);
  }

  /** Starts by itself with what is there: the queue, or everything if it is empty. */
  async function toggleAuto() {
    if (auto.on) return act({ do: "auto", on: false });
    if (!decks.queue.length && decks.songs.length) {
      const loaded = decks.state.decks.map((deck) => deck.track);
      const ids = await attempt(call("dj_arrange", { ids: decks.songs.filter((song) => song.duration > 45 && !song.broken && !loaded.includes(song.id)).map((song) => song.id) }));
      setQueue(ids ?? [], true);
    }
    act({ do: "auto", on: true });
  }
</script>

<div class={["songs", { alone: decks.mashing }]}>
  <section class="list">
    <div class="bar">
      <label class="find">
        <Icon name="search" size={17} />
        <input bind:value={query} placeholder={t("dj.search")} aria-label={t("dj.search")} spellcheck="false" />
        {#if query}<button aria-label={t("action.clear")} onclick={() => (query = "")}><Icon name="close" size={16} /></button>{/if}
      </label>
      {#if decks.waiting}<span class="dim small-text"><span class="spin"><Icon name="reset" size={14} /></span><span class="words">{tn("dj.hearing", decks.waiting)}</span></span>{/if}
      <span class="grow"></span>
      <button class="btn small" onclick={() => (online = true)}><Icon name="search" size={16} />{t("dj.addOnline")}</button>
      <button class="btn small main" aria-haspopup="menu" onclick={(event) => openMenu(event, addMenu)}><Icon name="plus" size={16} />{t("dj.add")}</button>
      <button class={["btn icon small bare raise", { raised }]} aria-pressed={raised} aria-label={t("dj.raise")} title={t("dj.raise")} onclick={() => (raised = !raised)}><Icon name="chevron" /></button>
      {#if onhide}<button class="btn icon small bare" aria-label={t("dj.hide")} title={t("dj.hide")} onclick={onhide}><Icon name="chevron" /></button>{/if}
    </div>

    {#if decks.songs.length}
      <div class="head row-grid">
        <span></span>
        {#each [["title", t("dj.title")], ["fits", t("dj.fits")], ["bpm", "BPM"], ["key", t("dj.key")], ["duration", t("dj.length")]] as const as [column, name] (column)}
          <button class={{ end: column !== "title" && column !== "fits" }} aria-pressed={order === column} onclick={() => sort(column)}>{name}</button>
        {/each}
      </div>
      <!-- svelte-ignore a11y_no_noninteractive_element_to_interactive_role -->
      <div class="rows" role="listbox" tabindex="0" aria-label={t("dj.songs")} onkeydown={keys} oncontextmenu={(event) => {
        const song = event.target === event.currentTarget && decks.byId.get(decks.picked ?? "");
        if (song) menuOf(event, song, true);
      }}>
        {#each rows as song (song.id)}
          {const side = $derived(decks.mashing ? mash.songs.indexOf(song.id) : decks.state.decks.findIndex((deck) => deck.track === song.id))}
          {const fit = $derived(fits.get(song.id))}
          <div
            id="dj-{song.id}"
            class={["song row-grid", { picked: decks.picked === song.id || chosen.has(song.id), broken: song.broken }]}
            role="option"
            tabindex="-1"
            aria-selected={decks.picked === song.id || chosen.has(song.id)}
            onpointerdown={(event) => grab(event, song)}
            onclick={(event) => pick(event, song)}
            onkeydown={() => {}}
            ondblclick={() => decks.mashing || load(freeSide(decks.state), song.id)}
            oncontextmenu={(event) => menuOf(event, song, true)}
          >
            {const heard = $derived(decks.heard === song.id)}
            <button class={["hear", { on: heard }]} tabindex="-1" disabled={song.broken} aria-label={heard ? t("action.stop") : t("dj.listen", { title: song.title })} title={heard ? t("action.stop") : t("dj.listenAbout")} onclick={(event) => (event.stopPropagation(), listenTo(song.id))} ondblclick={(event) => event.stopPropagation()}>
              <Icon name={heard ? "stop" : "play"} size={16} />
            </button>
            <span class="name clip">
              {#if side >= 0}<b style:background={COLORS[side]}>{decks.mashing ? side + 1 : LETTERS[side]}</b>{/if}
              <strong class="clip" dir="auto">{song.title}</strong>
              {#if song.artist}<small class="clip" dir="auto">{song.artist}</small>{/if}
              {#if song.edit}<i title={t("dj.isEdited")}><Icon name="scissors" size={14} /></i>{/if}
              {#if song.split}<i title={t("dj.isSplit")}><Icon name="people" size={14} /></i>{/if}
              {#if song.id in stems.busy}<small class="num">{number(stems.busy[song.id] * 100)}%</small>{/if}
            </span>
            {#if heard && sounding}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <span class="seeking" onpointerdown={(event) => event.stopPropagation()} ondblclick={(event) => event.stopPropagation()}>
                <span class="num dim">{clock(sounding.position)}</span>
                <Seek item={sounding} title={song.title}>{#snippet children(part)}<i style:--part={part}></i>{/snippet}</Seek>
              </span>
            {:else}
              <span class="fit {fit}">{#if fit}{t(`dj.fit.${fit}`)}{/if}</span>
            {/if}
            {#if heard && sounding}
              <!-- The bar has their place. -->
            {:else if song.heard}
              <span class={["num end", { unsure: song.sure < 0.35 }]}>{song.bpm ? number(song.bpm, 0) : "–"}</span>
              <span class="num end">{#if song.key}<i class="dot" style:background={keyColor(song.key)} title={noteName(song.key)}></i>{keyName(song.key)}{:else}–{/if}</span>
            {:else}
              <span class="end dim">{song.broken ? "!" : "…"}</span><span></span>
            {/if}
            <span class="num end dim">{clock(song.duration)}</span>
            <button class="dots" tabindex="-1" aria-haspopup="menu" aria-label={t("dj.songMore", { title: song.title })} title={t("dj.moreSong")} onclick={(event) => (event.stopPropagation(), menuOf(event, song, false))} ondblclick={(event) => event.stopPropagation()}><Icon name="more" /></button>
          </div>
        {/each}
        {#if !rows.length}<p class="none dim">{t("dj.noneFound", { query })}</p>{/if}
      </div>
    {:else if decks.ready}
      <div class="empty">
        <h2>{t("dj.noSongs")}</h2>
        <p class="dim">{t("dj.noSongsAbout")}</p>
        <div class="row">
          <button class="btn main" onclick={() => addFiles(false)}><Icon name="plus" />{t("dj.addFiles")}</button>
          <button class="btn" onclick={() => (online = true)}><Icon name="search" />{t("dj.addOnline")}</button>
        </div>
      </div>
    {/if}
  </section>

  {#if !decks.mashing}<section class={["queue", { over: decks.dragged?.over === "queue" }]} data-queue>
    <button class={["auto", { on: auto.on }]} aria-pressed={auto.on} disabled={!decks.songs.length} title={t("dj.autoAbout")} onclick={toggleAuto}>
      <Icon name={auto.on ? "pause" : "play"} size={18} /><span class="grow">{t("dj.auto")}</span>
      {#if auto.on && auto.leaves !== null}<small class="num">{t("dj.nextIn", { time: clock(Math.max(0, (auto.leaves - deck.at) / (deck.tempo || 1))) })}</small>{/if}
    </button>
    <div class="options">
      <button class="chip" aria-pressed={auto.highlights} title={t("dj.highlightsAbout")} onclick={() => act({ do: "highlights", on: !auto.highlights })}>{t("dj.highlights")}</button>
      <button class="chip" aria-pressed={decks.endless} title={t("dj.endlessAbout")} onclick={() => setQueue(decks.queue, !decks.endless)}>{t("dj.endless")}</button>
      {#if queued.length > 2}<button class="btn icon small bare" aria-label={t("dj.arrange")} title={t("dj.arrange")} onclick={arrange}><Icon name="wand" /></button>{/if}
    </div>
    <ol>
      {#each queued as song, at (song.id)}
        <li>
          <span class="dim num">{at + 1}</span>
          <span class="grow clip" dir="auto">{song.title}</span>
          <span class="tools">
            {#if at}<button aria-label={t("dj.up")} title={t("dj.up")} onclick={() => shift(at, -1)}><Icon name="chevron" size={16} /></button>{/if}
            <button aria-label={t("dj.takeOut")} title={t("dj.takeOut")} onclick={() => setQueue(decks.queue.filter((id) => id !== song.id))}><Icon name="close" size={15} /></button>
          </span>
          <span class="dim num small-text">{song.bpm ? number(song.bpm) : ""}</span>
        </li>
      {:else}
        <p class="dim small-text">{decks.endless ? t("dj.queueEndless") : t("dj.queueEmpty")}</p>
      {/each}
    </ol>
  </section>{/if}
</div>

{#if online}<Online onclose={() => (online = false)} />{/if}
<SongDialogs />

{#if decks.dragged}
  <Targets />
  <div class="ghost clip" style:left="{decks.dragged.x + 12}px" style:top="{decks.dragged.y + 8}px">{decks.dragged.title}</div>
{/if}

<style>
  .songs {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 270px;
    gap: 10px;
    flex: 1;
    min-height: 0;
  }
  .alone {
    grid-template-columns: minmax(0, 1fr);
  }
  .list,
  .queue {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-radius: 18px;
    background: var(--pane);
    overflow: hidden;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
    padding: 9px 9px 7px;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 0 1 280px;
    height: 32px;
    padding: 0 9px 0 11px;
    border-radius: 9px;
    background: var(--raised);
    color: var(--dim);
  }
  .find input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    user-select: text;
  }
  .find:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .bar > .dim {
    display: flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
  }
  .spin {
    animation: spin 1.1s linear infinite;
  }
  .raise {
    transform: rotate(180deg);
  }
  .raised {
    transform: none;
  }
  .row-grid {
    display: grid;
    grid-template-columns: 26px minmax(0, 1fr) 86px 52px 58px 52px 30px;
    align-items: center;
    gap: 8px;
    padding: 0 14px;
  }
  .head {
    flex: none;
    height: 24px;
    padding-inline-end: 25px;
    font-size: 12px;
    font-weight: 600;
    color: var(--faint);
  }
  .head button:hover,
  .head [aria-pressed="true"] {
    color: var(--text);
  }
  .end {
    text-align: end;
  }
  .rows {
    flex: 1;
    min-height: 0;
    overflow: hidden scroll;
    padding: 0 6px 8px;
    outline: none;
  }
  .rows:focus-visible .picked {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .song {
    height: 32px;
    padding: 0 8px;
    border-radius: 9px;
    content-visibility: auto;
    contain-intrinsic-size: auto 32px;
    touch-action: none;
  }
  .song:hover {
    background: var(--raised);
  }
  .hear {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 8px;
    color: var(--dim);
  }
  .hear:hover {
    background: var(--hover);
    color: var(--text);
  }
  .hear.on {
    background: var(--accent);
    color: var(--ink);
  }
  .hear:disabled {
    visibility: hidden;
  }
  .seeking {
    display: flex;
    align-items: center;
    grid-column: span 3;
    gap: 10px;
    height: 24px;
    --lift: -2px;
  }
  .seeking > span {
    min-width: 34px;
    text-align: end;
  }
  .seeking i {
    position: absolute;
    inset: 9px 0;
    border-radius: 9px;
    background: linear-gradient(to right, var(--accent) calc(var(--part) * 100%), var(--faint) 0);
  }
  :global([dir="rtl"]) .seeking i {
    background: linear-gradient(to left, var(--accent) calc(var(--part) * 100%), var(--faint) 0);
  }
  .picked,
  .picked:hover {
    background: var(--hover);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .name strong {
    font-weight: 590;
    flex: 0 1 auto;
  }
  .name small {
    flex: 0 2 auto;
    font-size: 13px;
    color: var(--dim);
  }
  .name b {
    display: grid;
    place-items: center;
    flex: none;
    width: 20px;
    height: 20px;
    border-radius: 6px;
    color: var(--ink);
    font-size: 12px;
  }
  .name i {
    color: var(--faint);
  }
  .dots {
    display: grid;
    place-items: center;
    width: 30px;
    height: 28px;
    border-radius: 8px;
    color: var(--faint);
  }
  .song:hover .dots,
  .picked .dots {
    color: var(--text);
  }
  .dots:hover {
    background: color-mix(in srgb, var(--text) 14%, transparent);
  }
  .fit {
    font-size: 12.5px;
    font-weight: 640;
  }
  .great {
    color: var(--good);
  }
  .good {
    color: var(--text);
  }
  .far {
    color: var(--faint);
    font-weight: 500;
  }
  .dot {
    display: inline-block;
    width: 9px;
    height: 9px;
    margin-inline-end: 6px;
    border-radius: 50%;
  }
  .unsure,
  .broken {
    color: var(--faint);
  }
  .none {
    padding: 18px;
    text-align: center;
  }
  .empty {
    display: grid;
    place-content: center;
    justify-items: center;
    flex: 1;
    gap: 7px;
    padding: 12px;
    text-align: center;
    overflow: auto;
  }
  .empty .row {
    margin-top: 8px;
  }
  .queue {
    padding: 9px;
  }
  .over {
    box-shadow: inset 0 0 0 3px var(--accent);
  }
  .auto {
    display: flex;
    align-items: center;
    flex: none;
    gap: 10px;
    height: 44px;
    padding: 0 14px;
    border-radius: 13px;
    background: var(--raised);
    font-size: 15px;
    font-weight: 680;
  }
  .auto:hover {
    background: var(--hover);
  }
  .auto.on {
    background: var(--accent);
    color: var(--ink);
  }
  .auto:disabled {
    opacity: 0.45;
  }
  .auto small {
    font-size: 12.5px;
    font-weight: 600;
  }
  .options {
    display: flex;
    align-items: center;
    flex: none;
    gap: 2px;
    padding: 7px 0 5px;
  }
  .options .chip {
    height: 28px;
    padding: 0 10px;
    font-size: 12.5px;
  }
  .options .btn {
    height: 28px;
    margin-inline-start: auto;
  }
  ol {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 9px;
    height: 30px;
    padding: 0 6px;
    border-radius: 8px;
  }
  li:hover {
    background: var(--raised);
  }
  .tools {
    display: none;
  }
  li:hover .tools,
  li:focus-within .tools {
    display: flex;
    gap: 2px;
  }
  .tools button {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 7px;
    color: var(--dim);
  }
  .tools button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .tools button:first-child:not(:last-child) :global(svg) {
    transform: rotate(180deg);
  }
  ol p {
    padding: 8px 6px;
  }
  .ghost {
    position: fixed;
    z-index: 90;
    max-width: 260px;
    padding: 7px 13px;
    border-radius: 10px;
    background: var(--solid);
    color: var(--on-solid);
    font-weight: 620;
    pointer-events: none;
  }
  @media (max-width: 1060px) {
    .songs:not(.alone) {
      grid-template-columns: minmax(0, 1fr) 200px;
    }
    .words {
      display: none;
    }
    .find {
      flex: 1 1 90px;
      min-width: 0;
    }
    .bar .grow {
      display: none;
    }
    .options {
      flex-wrap: wrap;
    }
  }
</style>
