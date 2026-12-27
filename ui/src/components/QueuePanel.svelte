<script lang="ts">
  // The queue and the playlists, in a panel over whatever page is open.
  import { onMount } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import { call } from "../lib/bridge";
  import { clock, number, t, tn } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { PALETTE } from "../lib/palette";
  import { clearQueue, deletePlaylist, isRunning, movePlaylist, moveEntries, placesOf, playPlaylist, playlistMenu, queue, queueItems, removeEntries, setQueue, togglePause, totalTime, type Turn } from "../lib/queue.svelte";
  import { app, attempt, openEditor, soundColor } from "../lib/state.svelte";
  import Bars from "./Bars.svelte";
  import Icon from "./Icon.svelte";
  import Seek from "./Seek.svelte";
  import Slider from "./Slider.svelte";
  import SortList from "./SortList.svelte";
  import Track from "./Track.svelte";

  let node = $state<HTMLElement | null>(null);
  let list = $state<"coming" | "played">("coming");
  let tuning = $state(false);
  let between = $state<number | null>(null);

  const { status, repeat, shuffle } = $derived(app.queue);
  const running = $derived(isRunning());
  const current = $derived(queue.current);
  const sound = $derived(current?.item ?? null);
  const position = $derived(queue.playing?.position ?? 0);
  const recent = $derived(list === "played" ? queue.played.toReversed() : []);
  const everything = $derived([...queue.played, ...(current ? [current] : []), ...queue.coming]);
  const playlists = $derived(app.playlists.map((playlist) => ({ key: playlist.id, playlist })));
  const pause = $derived(between ?? app.queue.between);

  // Shown again once there is nothing left to look back at.
  $effect(() => {
    if (!queue.played.length) list = "coming";
  });

  const still = () => app.settings.reduceMotion || matchMedia("(prefers-reduced-motion: reduce)").matches;
  const slide = $derived({ x: document.documentElement.dir === "rtl" ? -380 : 380, duration: still() ? 0 : 260, easing: cubicOut, opacity: 1 });

  onMount(() => {
    node?.focus({ preventScroll: true });
    return () => document.querySelector<HTMLElement>("[data-queue-button]")?.focus({ preventScroll: true });
  });

  const nextRepeat = { off: "all", all: "one", one: "off" } as const;
  const gapText = (seconds: number) => {
    const amount = number(Math.abs(seconds), 1);
    return seconds < 0 ? t("queue.overlap", { seconds: amount }) : seconds > 0 ? t("queue.gap", { seconds: amount }) : t("queue.straight");
  };

  const turnMenu = (turn: Turn, played = false): MenuItem[] => [
    { label: t("queue.playNow"), icon: "play", run: () => attempt(call("queue_play", { entry: turn.id })) },
    ...queueItems([turn.sound]),
    { label: t("sound.openEditor"), icon: "wave", divided: true, run: () => openEditor(turn.sound) },
    ...(played || turn.key !== current?.key ? [{ label: t("queue.remove"), icon: "close" as const, divided: true, run: () => removeEntries([turn.id]) }] : []),
  ];

  const save = () => (app.sheet = { type: "playlist", playlist: null, adding: everything.map((turn) => turn.sound) });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<aside
  bind:this={node}
  tabindex="-1"
  aria-label={t("queue.title")}
  data-queue={queue.tab === "queue" ? "" : undefined}
  transition:fly={slide}
  onkeydown={(event) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    queue.open = false;
  }}
>
  <header>
    <div class="tabs" role="tablist">
      <button class="chip" role="tab" aria-selected={queue.tab === "queue"} onclick={() => (queue.tab = "queue")}>{t("queue.title")}</button>
      <button class="chip" role="tab" aria-selected={queue.tab === "playlists"} onclick={() => (queue.tab = "playlists")}>{t("playlist.title")}</button>
    </div>
    <button class="btn icon small bare" aria-label={t("action.close")} title={t("action.close")} onclick={() => (queue.open = false)}><Icon name="close" /></button>
  </header>

  {#if queue.tab === "playlists"}
    <SortList
      items={playlists}
      height={64}
      label={t("playlist.title")}
      title={({ playlist }) => `${playlist.name}, ${tn("sounds.count", placesOf(playlist).length)}`}
      dropping={({ playlist }) => ({ "data-playlist": playlist.id })}
      onactivate={({ playlist }) => ((app.shelf = playlist.id), (app.page = "sounds"))}
      onmove={({ playlist }, before) => movePlaylist(playlist.id, before?.playlist.id ?? null)}
      onremove={({ playlist }) => deletePlaylist(playlist)}
      onmenu={(event, { playlist }, atPointer) => openMenu(event, () => playlistMenu(playlist), atPointer)}
    >
      {#snippet header()}
        <button class="new" onclick={() => (app.sheet = { type: "playlist", playlist: null })}><span><Icon name="plus" size={20} /></span>{t("playlist.new")}</button>
      {/snippet}
      {#snippet row({ playlist })}
        {const sounds = $derived(placesOf(playlist).map(({ item }) => item))}
        <span class={["disc", { aimed: queue.drop && "playlist" in queue.drop && queue.drop.playlist === playlist.id }]} style:background={PALETTE[playlist.color % PALETTE.length]}>
          {#if playlist.emoji}{playlist.emoji}{:else}<Icon name="playlist" size={22} />{/if}
        </span>
        <span class="grow name">
          <strong class="clip" dir="auto">{playlist.name}</strong>
          <span class="dim small-text num">{tn("sounds.count", sounds.length)}{#if sounds.length}, {totalTime(sounds)}{/if}</span>
        </span>
      {/snippet}
      {#snippet actions({ playlist })}
        <button class="btn icon small go" tabindex="-1" disabled={!placesOf(playlist).length} aria-label="{t('playlist.play')}: {playlist.name}" title={t("playlist.play")} onclick={() => playPlaylist(playlist)}><Icon name="play" size={17} /></button>
        <button class="btn icon small bare" tabindex="-1" aria-label="{t('playlist.options')}: {playlist.name}" title={t("playlist.options")} onclick={(event) => openMenu(event, () => playlistMenu(playlist))}><Icon name="more" /></button>
      {/snippet}
      {#snippet empty()}
        <div class="nothing"><h2>{t("playlist.none")}</h2><p class="dim">{t("playlist.noneHint")}</p></div>
      {/snippet}
    </SortList>
  {:else if !everything.length}
    <div class={["nothing", "whole", { aimed: queue.drop }]}>
      <div class="ghosts" aria-hidden="true">{#each [9, 2, 6] as color, at (at)}<i style:background={PALETTE[color]} style:--at={at}></i>{/each}</div>
      <h2>{t("queue.empty")}</h2>
      <p class="dim">{t("queue.emptyHint")}</p>
      {#if app.playlists.length}<button class="btn" onclick={() => (queue.tab = "playlists")}><Icon name="playlist" />{t("queue.pickPlaylist")}</button>{/if}
    </div>
  {:else}
    <SortList
      items={list === "coming" ? queue.coming : recent}
      label={list === "coming" ? t("queue.coming") : t("queue.played")}
      title={(turn) => t("sound.play", { title: turn.item.title })}
      target={queue.drop && "queue" in queue.drop && list === "coming" ? queue.drop.queue : undefined}
      dropping={(turn) => (list === "coming" ? { "data-queue": turn.id } : {})}
      onactivate={(turn) => attempt(call("queue_play", { entry: turn.id }))}
      onmove={list === "coming" ? (turn, before) => moveEntries([turn.id], before?.id ?? null) : undefined}
      onremove={(turn) => removeEntries([turn.id])}
      onmenu={(event, turn, atPointer) => openMenu(event, () => turnMenu(turn, list === "played"), atPointer)}
    >
      {#snippet header()}
        {#if sound}
          <div class={["cover", { idle: status === "stopped" }]} style:background={soundColor(sound)} role="presentation" oncontextmenu={(event) => current && openMenu(event, () => turnMenu(current), true)}>
            {#key current?.key}<span class="emoji">{#if sound.emoji}{sound.emoji}{:else}<Icon name="wave" size={84} />{/if}</span>{/key}
            <div class="wave">
              {#snippet bars(part: number)}<Bars bars={sound.bars} count={64} played={Math.round(part * 400) / 400} />{/snippet}
              {#if queue.playing}<Seek item={queue.playing} title={sound.title} marker="var(--ink)" children={bars} />{:else}{@render bars(0)}{/if}
            </div>
          </div>
          <div class="about">
            <h2 class="clip" dir="auto">{sound.title}</h2>
            <span class="dim num small-text">{clock(position)} / {clock(queue.playing?.duration ?? sound.duration)}</span>
          </div>
        {:else}
          <div class="done"><h2>{t("queue.finished")}</h2></div>
        {/if}

        <div class="transport">
          <button class={["btn icon bare", { on: shuffle }]} aria-pressed={shuffle} aria-label={t("queue.shuffle")} title={t("queue.shuffle")} onclick={() => setQueue({ shuffle: !shuffle })}><Icon name="shuffle" size={20} /></button>
          <button class="btn icon bare flip" aria-label={t("queue.previous")} title={t("queue.previous")} onclick={() => attempt(call("queue_previous"))}><Icon name="previous" size={22} /></button>
          <button class="btn icon main big" aria-label={running ? t("action.pause") : t("sound.play", { title: t("queue.title") })} title={running ? t("action.pause") : t("queue.play")} onclick={togglePause}><Icon name={running ? "pause" : "play"} size={26} /></button>
          <button class="btn icon bare flip" aria-label={t("queue.skip")} title={t("queue.skip")} disabled={!sound} onclick={() => attempt(call("queue_next"))}><Icon name="next" size={22} /></button>
          <button class={["btn icon bare", { on: repeat !== "off" }]} aria-label="{t('queue.repeat')}: {t(`queue.repeat.${repeat}`)}" title={t(`queue.repeat.${repeat}`)} onclick={() => setQueue({ repeat: nextRepeat[repeat] })}><Icon name={repeat === "one" ? "repeatOne" : "loop"} size={20} /></button>
        </div>

        <div class="bar">
          <button class="which" aria-pressed={list === "coming"} onclick={() => (list = "coming")}>{t("queue.coming")} <span class="num">{number(queue.coming.length)}</span></button>
          {#if queue.played.length}<button class="which" aria-pressed={list === "played"} onclick={() => (list = "played")}>{t("queue.played")} <span class="num">{number(queue.played.length)}</span></button>{/if}
          <span class="grow"></span>
          <button class={["btn icon small bare", { on: app.queue.between !== 0 }]} aria-expanded={tuning} aria-label={t("queue.between")} title={t("queue.between")} onclick={() => (tuning = !tuning)}><Icon name="sliders" /></button>
          <button class="btn icon small bare" aria-label={t("queue.save")} title={t("queue.save")} onclick={save}><Icon name="playlist" /></button>
          <button class="btn icon small bare" aria-label={t("queue.clear")} title={t("queue.clear")} onclick={clearQueue}><Icon name="trash" /></button>
        </div>
        {#if tuning}
          <div class="tuning">
            <div class="row"><strong class="grow">{t("queue.between")}</strong><span class="num">{gapText(pause)}</span></div>
            <Slider
              label={t("queue.between")}
              value={pause}
              text={gapText(pause)}
              min={-12}
              max={12}
              step={0.5}
              reset={0}
              oninput={(value) => (between = value)}
              onchange={(value) => setQueue({ between: value }).then(() => (between = null))}
            />
            <div class="ends dim small-text"><span>{t("queue.overlapping")}</span><span>{t("queue.pausing")}</span></div>
          </div>
        {/if}
      {/snippet}
      {#snippet row(turn)}<Track sound={turn.item} failed={turn.failed} faded={list === "played"} />{/snippet}
      {#snippet actions(turn)}
        <button class="btn icon small bare remove" tabindex="-1" aria-label="{t('queue.remove')}: {turn.item.title}" title={t("queue.remove")} onclick={() => removeEntries([turn.id])}><Icon name="close" size={16} /></button>
      {/snippet}
      {#snippet empty()}
        {#if sound}<p class="last dim">{t("queue.last")}</p>{/if}
      {/snippet}
    </SortList>
  {/if}
</aside>

<style>
  aside {
    position: fixed;
    inset-block: 54px 102px;
    inset-inline-end: 12px;
    z-index: 30;
    display: flex;
    flex-direction: column;
    width: 364px;
    border-radius: 22px;
    background: var(--pane);
    box-shadow: var(--shadow);
    overflow: hidden;
    outline: none;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 12px 12px 10px;
  }
  .tabs {
    display: flex;
    gap: 2px;
  }
  .cover {
    position: relative;
    height: clamp(118px, 26vh, 196px);
    border-radius: 18px;
    color: var(--ink);
    transition: background 0.3s;
  }
  .emoji {
    position: absolute;
    inset: 0 0 46px;
    display: grid;
    place-items: center;
    font-size: clamp(46px, 12.5vh, 92px);
    line-height: 1;
    animation: arrive 0.34s var(--ease);
  }
  .idle .emoji {
    opacity: 0.75;
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: scale(0.7) rotate(-10deg);
    }
  }
  .wave {
    position: absolute;
    inset-inline: 16px;
    bottom: 12px;
    height: 36px;
  }
  .about {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 12px 6px 0;
  }
  .about h2 {
    flex: 1;
    min-width: 0;
    font-size: 18px;
    font-weight: 720;
  }
  /* Next to the picture, whichever way the title itself is written. */
  :global([dir="rtl"]) :is(.about h2, .name strong) {
    text-align: right;
  }
  .done {
    padding: 22px 6px 8px;
    text-align: center;
  }
  .transport {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 10px 0 14px;
  }
  .transport .bare {
    width: 44px;
    height: 44px;
    border-radius: 14px;
    color: var(--text);
  }
  .transport .main {
    width: 60px;
    height: 60px;
    border-radius: 20px;
  }
  .transport .bare:not(.flip) {
    color: var(--dim);
  }
  .bar .on,
  .transport .bare.on {
    background: var(--accent);
    color: var(--ink);
  }
  /* The sound runs from right to left there. */
  :global([dir="rtl"]) .flip :global(svg) {
    transform: scaleX(-1);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 0 8px 6px;
  }
  :global([dir="rtl"]) .bar {
    padding: 0 6px 8px 0;
  }
  .which {
    height: 32px;
    margin-inline-end: 10px;
    font-size: 15px;
    font-weight: 680;
    color: var(--dim);
  }
  .which span {
    margin-inline-start: 2px;
    font-weight: 600;
    opacity: 0.7;
  }
  .which:hover,
  .which[aria-pressed="true"] {
    color: var(--text);
  }
  .tuning {
    margin-bottom: 10px;
    padding: 12px 14px 10px;
    border-radius: 16px;
    background: var(--raised);
    --track: color-mix(in srgb, var(--text), transparent 84%);
    animation: fade 0.14s;
  }
  .tuning .row {
    margin-bottom: 6px;
  }
  .tuning .num {
    font-weight: 600;
  }
  .ends {
    display: flex;
    justify-content: space-between;
  }
  /* A small window keeps room for what comes next. */
  @media (max-height: 640px) {
    .cover {
      height: 76px;
    }
    .emoji {
      inset: 0;
      inset-inline-end: auto;
      width: 84px;
      font-size: 42px;
    }
    .emoji :global(svg) {
      width: 42px;
    }
    .wave {
      inset-inline: 84px 16px;
      bottom: 18px;
      height: 40px;
    }
    .about {
      padding-top: 8px;
    }
    .transport {
      padding: 4px 0 6px;
    }
    .transport .bare {
      width: 40px;
      height: 40px;
    }
    .transport .main {
      width: 48px;
      height: 48px;
      border-radius: 16px;
    }
    .bar {
      padding-block-end: 2px;
    }
  }
  .remove {
    margin-inline-end: 6px;
    opacity: 0;
  }
  :global(.row):hover > .remove,
  :global(.row):focus-within > .remove {
    opacity: 1;
  }
  aside .btn.small.bare:hover:not(.on) {
    background: var(--hover);
  }
  .go {
    background: var(--hover);
  }
  .go:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .go + .btn {
    margin-inline: 2px 6px;
  }
  .new {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    height: 60px;
    padding-inline: 8px;
    border-radius: 14px;
    font-weight: 620;
    font-size: 14.5px;
  }
  .new:hover {
    background: var(--raised);
  }
  .new span,
  .disc {
    display: grid;
    place-items: center;
    flex: none;
    width: 48px;
    height: 48px;
    border-radius: 14px;
  }
  .new span {
    background: var(--hover);
  }
  .disc {
    color: var(--ink);
    font-size: 25px;
    transition: transform 0.16s var(--ease);
  }
  .disc.aimed {
    transform: scale(1.12);
    box-shadow: 0 0 0 3px var(--text);
  }
  .name strong,
  .name span {
    display: block;
  }
  .name strong {
    font-size: 14.5px;
    font-weight: 640;
  }
  .nothing {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 8px;
    padding: 34px 24px;
    text-align: center;
  }
  .nothing .btn {
    margin-top: 10px;
  }
  .whole {
    flex: 1;
    margin: 0 12px 12px;
    border-radius: 18px;
  }
  .whole.aimed {
    background: var(--raised);
    box-shadow: inset 0 0 0 3px var(--accent);
  }
  .ghosts {
    display: flex;
    margin-bottom: 14px;
  }
  .ghosts i {
    width: 62px;
    height: 62px;
    margin-inline: -8px;
    border-radius: 18px;
    transform: rotate(calc((var(--at) - 1) * 9deg)) translateY(calc((var(--at) - 1) * (var(--at) - 1) * 6px));
    box-shadow: 0 0 0 4px var(--pane);
  }
  .last {
    padding: 18px 6px;
    text-align: center;
  }
</style>
