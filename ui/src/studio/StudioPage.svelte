<script lang="ts">
  // The sound editor. Loaded only when its page is opened.
  import { onMount } from "svelte";
  import type { Clip, ProjectInfo } from "../lib/api";
  import { call, pickFiles, pickSavePath } from "../lib/bridge";
  import { copied, isPlain } from "../lib/copied.svelte";
  import { t, tn } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { openPaths } from "../lib/paths";
  import { app, attempt, watchLevels } from "../lib/state.svelte";
  import Icon, { type IconName } from "../components/Icon.svelte";
  import Adjust from "./Adjust.svelte";
  import { label } from "./draw";
  import * as edit from "./edit";
  import Library from "./Library.svelte";
  import SaveSheet from "./SaveSheet.svelte";
  import { studio } from "./studio.svelte";
  import { percent } from "../dj/time";
  import { dj } from "./dj/dj.svelte";
  import { djMenu } from "./dj/menu";
  import DjPanel from "./dj/DjPanel.svelte";
  import Tempo from "./Tempo.svelte";
  import Timeline from "./Timeline.svelte";

  let tempo = $state<ReturnType<typeof Tempo> | null>(null);
  let timeline = $state<ReturnType<typeof Timeline> | null>(null);
  let projects = $state.raw<ProjectInfo[]>([]);
  let saving = $state(false);
  let naming = $state(false);

  const mac = $derived(app.platform === "macos");
  const ctrl = $derived(mac ? "⌘" : "Ctrl ");
  const list = async () => (projects = (await call("studio_projects").catch(() => [])) ?? []);

  onMount(() => {
    const wanted = app.editing;
    app.editing = null;
    studio.load(wanted).then(list);
    app.dropper = drop;
    const flush = () => void studio.flush();
    addEventListener("pagehide", flush);
    return () => {
      app.dropper = null;
      removeEventListener("pagehide", flush);
      studio.carried = null;
      studio.settle();
      flush();
      studio.forgetPictures();
    };
  });
  // Another sound was chosen while the page was open already.
  $effect(() => {
    if (!app.editing || !studio.loaded) return;
    const wanted = app.editing;
    app.editing = null;
    studio.start(wanted).then(list);
  });

  $effect(() => {
    if (studio.recording) return watchLevels();
  });

  /** Files from the system, dropped where the pointer is. */
  function drop(event: { type: "over" | "drop"; x: number; y: number; paths?: string[] } | { type: "leave" }) {
    if (event.type === "leave") return void (studio.carried = null);
    studio.carried = { title: "", color: "var(--text)", duration: null, x: event.x, y: event.y };
    if (event.type === "over") return;
    const to = timeline?.target() ?? null;
    studio.carried = null;
    const paths = event.paths ?? [];
    if (paths.some((path) => /\.yap(pack|voice)$/i.test(path))) return void openPaths(paths);
    studio.addFiles(paths, to ?? {});
  }

  async function addFiles() {
    const paths = await pickFiles({ many: true, filters: [{ name: t("add.audio"), extensions: ["mp3", "wav", "ogg", "opus", "flac", "m4a", "aac", "webm", "mp4", "aiff"] }] });
    if (paths.length) await studio.addFiles(paths);
  }

  async function save() {
    if (studio.empty) return;
    if (studio.sound) await studio.save(studio.sound.id);
    else saving = true;
    list();
  }

  async function exportAs(extension: "mp3" | "wav") {
    const name = (studio.project?.name || t("studio.untitled")).replace(/[<>:"/\\|?*]/g, "_");
    const path = await pickSavePath(name, extension);
    if (path) studio.export(path);
  }

  const saveMenu = (): MenuItem[] => [
    ...(studio.sound ? [{ label: t("studio.saveNew"), icon: "plus" as const, run: () => (saving = true) }] : []),
    { label: t("studio.exportMp3"), icon: "upload", divided: !!studio.sound, run: () => exportAs("mp3") },
    { label: t("studio.exportWav"), icon: "upload", run: () => exportAs("wav") },
    ...(studio.sound?.before
      ? [{ label: t("studio.restore"), icon: "reset" as const, divided: true, run: () => attempt(call("restore_original", { id: studio.sound!.id })) }]
      : []),
  ];

  const projectMenu = (): MenuItem[] => [
    { label: t("studio.new"), icon: "plus", run: () => studio.start().then(list) },
    ...(studio.project ? [{ label: t("action.rename"), icon: "pencil" as const, run: () => (naming = true) }] : []),
    ...projects.filter((item) => item.id !== studio.project?.id).slice(0, 12).map((item, at) => ({
      label: item.name || t("studio.untitled"), icon: "wave" as const, divided: at === 0, note: label(item.duration, 1),
      run: () => studio.open(item.id).then(list),
    })),
    ...(studio.project
      ? [{ label: t("studio.deleteProject"), icon: "trash" as const, danger: true, divided: true, run: () => studio.remove(studio.project!.id).then(list) }]
      : []),
  ];

  function rename(event: Event) {
    const name = (event.currentTarget as HTMLInputElement).value.trim();
    if (naming && name && name !== studio.project?.name) studio.patchProject({ name });
    naming = false;
  }

  const selected = $derived(!!studio.range || studio.clips.size > 0);
  const span = $derived.by(() => {
    if (studio.range) return studio.range.to - studio.range.from;
    const { chosen } = studio;
    return chosen.length ? Math.max(...chosen.map(edit.endOf)) - Math.min(...chosen.map((clip) => clip.start)) : 0;
  });
  const gain = (by: number) => studio.change((clip) => ({ ...clip, gain: Math.min(5, Math.max(0, clip.gain * by)) }));
  const showDj = () => studio.showPanel(studio.panelOpen && studio.panel === "dj" ? null : "dj");
  const adjust = () => ((studio.scope = "clips"), studio.showPanel("adjust"));

  function pasteEffects() {
    const held = copied();
    if (held && studio.chosen.length) studio.pasteEffects(held);
  }

  function more(): MenuItem[] {
    const { range, chosen } = studio;
    const dj = range ? [] : djMenu();
    const length = Math.min(3, Math.max(0.05, span / 2));
    return [
      { label: t("studio.cut"), icon: "scissors", note: `${ctrl}X`, run: () => studio.cut() },
      { label: t("studio.copy"), icon: "copy", note: `${ctrl}C`, run: () => void studio.copy() },
      { label: t("studio.paste"), icon: "download", note: `${ctrl}V`, run: () => studio.paste() },
      { label: t("sound.duplicate"), icon: "copy", note: `${ctrl}D`, run: () => studio.duplicate() },
      ...dj,
      ...(range
        ? [
            { label: t("studio.keepOnly"), icon: "check" as const, divided: true, run: () => studio.keepOnly() },
            { label: t("studio.silence"), icon: "speakerOff" as const, note: "Shift Del", run: () => studio.silence() },
            { label: t("studio.censor"), icon: "warning" as const, run: () => studio.censor() },
            { label: t("studio.learnNoise"), icon: "ear" as const, run: () => studio.learnNoise(0.8) },
          ]
        : [
            { label: t("studio.split"), icon: "scissors" as const, divided: true, note: "S", run: () => studio.split() },
            { label: t("studio.closeGap"), icon: "trash" as const, note: "Shift Del", run: () => studio.delete(true) },
          ]),
      ...(chosen.length > 1 && !range ? [{ label: t("studio.join"), icon: "link" as const, run: () => studio.joinPieces() }] : []),
      { label: t("studio.fadeIn"), icon: "wave", divided: true, run: () => studio.change((clip) => ({ ...clip, fadeIn: edit.whole(Math.min(length, clip.length / 2)) })) },
      { label: t("studio.fadeOut"), icon: "wave", run: () => studio.change((clip) => ({ ...clip, fadeOut: edit.whole(Math.min(length, clip.length / 2)) })) },
      { label: t("editor.reverse"), icon: "back", run: () => studio.reshape({ reverse: !chosen[0]?.reverse }) },
      { label: t("studio.effects"), icon: "wand", run: adjust },
      ...(chosen[0] && !isPlain(chosen[0]) ? [{ label: t("effects.copy"), icon: "copy" as const, note: `${ctrl}Alt C`, run: () => studio.copyEffects() }] : []),
      ...(copied() ? [{ label: t("effects.paste"), icon: "download" as const, note: `${ctrl}Alt V`, run: pasteEffects }] : []),
      { label: t("action.delete"), icon: "trash", danger: true, divided: true, note: "Del", run: () => studio.delete() },
    ];
  }

  /** Around the cursor, if that is on screen. */
  const zoom = (by: number) => studio.view.zoom(by, (studio.cursor - studio.view.from) * studio.view.scale);

  function areaMenu(_at: number, _clip: Clip | null): MenuItem[] {
    if (selected) return more();
    return [
      { label: t("studio.paste"), icon: "download", note: `${ctrl}V`, run: () => studio.paste() },
      { label: t("studio.addFile"), icon: "folder", run: addFiles },
      { label: t("studio.selectAll"), icon: "check", note: `${ctrl}A`, run: () => studio.selectAll() },
      { label: t("studio.addTrack"), icon: "plus", divided: true, run: () => studio.addTrack() },
    ];
  }

  /** The button in focus was clicked, like the tab that led here. `:focus-visible` cannot tell, because any key makes it true. */
  let clicked = true;

  function onkeydown(event: KeyboardEvent) {
    if (event.code === "Tab") clicked = false;
    if (app.sheet || saving) return;
    const target = event.target as HTMLElement;
    if (target.closest?.("input:not([type=range]), textarea, dialog, [role=menu]")) return;
    const held = event.ctrlKey || event.metaKey;
    const act = (run: () => unknown) => {
      event.preventDefault();
      run();
    };
    if (held && !event.altKey) {
      const keys: Record<string, () => unknown> = {
        KeyZ: () => (event.shiftKey ? studio.redo() : studio.undo()),
        KeyY: () => studio.redo(),
        KeyX: () => studio.cut(),
        KeyC: () => studio.copy(),
        KeyV: () => studio.paste(),
        KeyD: () => studio.duplicate(),
        KeyA: () => studio.selectAll(),
        KeyS: save,
        KeyO: addFiles,
        KeyE: () => studio.split(),
        Equal: () => zoom(1.5),
        Minus: () => zoom(1 / 1.5),
        Digit0: () => studio.view.fit(true),
      };
      if (keys[event.code]) act(keys[event.code]);
      return;
    }
    if (held && event.code === "KeyC") return act(() => studio.copyEffects());
    if (held && event.code === "KeyV") return act(pasteEffects);
    if (event.altKey) return;
    if (event.code === "Space" && target instanceof HTMLButtonElement) {
      // Somebody who gets around with the keyboard presses the button they are on.
      if (!clicked) return;
      target.blur();
    }
    // A focused slider keeps its arrows.
    if (target instanceof HTMLInputElement && event.code.startsWith("Arrow")) return;
    const nudge = (by: number) => studio.go(studio.cursor + (by * (event.shiftKey ? 60 : 6)) / studio.view.scale);
    const keys: Record<string, () => unknown> = {
      Space: () => studio.toggle(),
      KeyS: () => studio.split(),
      KeyL: () => studio.loop(),
      KeyR: () => studio.record(),
      KeyV: () => studio.showLine(),
      KeyT: () => tempo?.tap(),
      KeyD: showDj,
      KeyP: () => studio.showPanel(studio.panelOpen ? null : studio.panel),
      KeyF: () => studio.view.fit(true),
      Delete: () => studio.delete(event.shiftKey ? !studio.range : !!studio.range),
      Backspace: () => studio.delete(event.shiftKey ? !studio.range : !!studio.range),
      Escape: () => studio.setRange(null),
      Home: () => (studio.go(0), studio.view.glide(0)),
      End: () => (studio.go(studio.length), studio.view.show(studio.length)),
      ArrowLeft: () => nudge(-1),
      ArrowRight: () => nudge(1),
      Equal: () => zoom(1.5),
      NumpadAdd: () => zoom(1.5),
      Minus: () => zoom(1 / 1.5),
      NumpadSubtract: () => zoom(1 / 1.5),
    };
    if (keys[event.code]) act(keys[event.code]);
  }

  const LINES = [{ id: "points", name: "studio.lineVolume" }, { id: "sweep", name: "studio.lineFilter" }, { id: "bass", name: "studio.lineBass" }] as const;
  const panelName = $derived(studio.panelOpen ? t("studio.hidePanel") : t("studio.showPanel"));
  const shownTime = $derived(studio.recording ? studio.recording.at + studio.recorded : (studio.playing?.position ?? studio.cursor));
</script>

<svelte:window {onkeydown} onpointerdowncapture={() => (clicked = true)} />

{#snippet tool(icon: IconName, name: string, key: string, run: () => void, options: { on?: boolean; off?: boolean; hot?: boolean } = {})}
  <button class={["btn icon small bare tool", { on: options.on, hot: options.hot }]} aria-label={name} title={key ? `${name} (${key})` : name} aria-pressed={options.on} disabled={options.off} onclick={(event) => (event.currentTarget.blur(), run())}><Icon name={icon} size={18} /></button>
{/snippet}

{#snippet starter(icon: IconName, color: string, title: string, about: string, run: () => void)}
  <button class="starter" onclick={run}>
    <span style:background={color}><Icon name={icon} size={24} /></span>
    <strong>{title}</strong>
    <small>{about}</small>
  </button>
{/snippet}

<div class="page">
  <section>
    <div class="bar">
      {#if naming && studio.project}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field title" value={studio.project.name} aria-label={t("action.rename")} dir="auto" autofocus onblur={rename} onkeydown={(event) => (event.key === "Enter" ? event.currentTarget.blur() : event.key === "Escape" && (naming = false))} />
      {:else}
        <button class="title" onclick={(event) => (list(), openMenu(event, projectMenu))} ondblclick={() => (naming = true)}>
          <span class="clip" dir="auto">{studio.project ? studio.project.name || t("studio.untitled") : t("studio.projects")}</span><Icon name="chevron" size={16} />
        </button>
      {/if}

      <div class="group past">
        {@render tool("undo", t("action.undo"), `${ctrl}Z`, () => studio.undo(), { off: !studio.canUndo })}
        {@render tool("redo", t("studio.redo"), `${ctrl}Y`, () => studio.redo(), { off: !studio.canRedo })}
      </div>

      <div class="transport">
        {@render tool("record", studio.recording ? t("add.stopRecording") : t("studio.record"), "R", () => studio.record(), { hot: !!studio.recording })}
        <button class="play" aria-label={studio.playing && !studio.playing.paused ? t("action.pause") : t("studio.play")} title="{t('studio.play')} ({t('studio.space')})" disabled={studio.empty} onclick={(event) => (event.currentTarget.blur(), studio.toggle())}>
          <Icon name={studio.playing && !studio.playing.paused ? "pause" : "play"} size={22} />
        </button>
        {@render tool("loop", t("studio.loop"), "L", () => studio.loop(), { on: studio.looping })}
        <span class="time num" dir="ltr"><b>{label(shownTime, 0.01)}</b><small>{label(studio.length, 0.1)}</small></span>
      </div>

      <div class="group">
        {@render tool("scissors", t("studio.split"), "S", () => studio.split(), { off: studio.empty })}
        {@render tool("line", t("studio.lines"), "V", () => studio.showLine(), { on: !!studio.line, off: studio.empty })}
        {@render tool("people", t("studio.toOthers"), "", () => (studio.toOthers = !studio.toOthers), { on: studio.toOthers })}
      </div>

      <button class={["btn small dj", { on: studio.panelOpen && studio.panel === "dj" }]} title="{t('studio.dj.title')} (D)" aria-pressed={studio.panelOpen && studio.panel === "dj"} disabled={studio.empty} onclick={(event) => (event.currentTarget.blur(), showDj())}><Icon name="wand" size={18} />{t("studio.dj")}</button>

      <Tempo bind:this={tempo} />

      <div class="group zoom">
        {@render tool("minus", t("studio.zoomOut"), "-", () => zoom(1 / 1.5))}
        {@render tool("fit", t("studio.zoomFit"), "F", () => studio.view.fit(true))}
        {@render tool("plus", t("studio.zoomIn"), "+", () => zoom(1.5))}
      </div>

      <div class="save">
        <button class="btn main small" disabled={studio.empty || !!studio.busy} title={studio.sound ? t("studio.saveInto", { title: studio.sound.title }) : t("studio.saveNew")} onclick={save}>{t("action.save")}</button>
        <button class="btn main small arrow" aria-label={t("studio.saveOptions")} disabled={studio.empty || !!studio.busy} onclick={(event) => openMenu(event, saveMenu)}><Icon name="chevron" size={16} /></button>
      </div>
    </div>

    {#if studio.project && (!studio.empty || studio.adding || studio.recording)}
      <Timeline bind:this={timeline} menu={areaMenu} />
      <div class="foot">
        {#if studio.busy || studio.adding}
          <div class="actions busy">
            <span class="spin"><Icon name="reset" size={18} /></span>{t(studio.busy ?? "studio.adding")}
            {#if studio.busy === "studio.splitting" && studio.working}
              {const media = $derived(studio.working)}
              <span class="num">{percent(dj.progress(media))}</span>
              <button class="dots" aria-label={t("action.cancel")} title={t("action.cancel")} onclick={() => dj.cancelSplit(media)}><Icon name="close" size={16} /></button>
            {/if}
          </div>
        {:else if studio.recording}
          <div class="actions busy">
            <i class="level" style:transform="scale({1 + Math.min(1, app.levels.mic * 1.6)})"></i>{t("studio.recordingNow")}
            <button class="btn small main" onclick={() => studio.record()}><Icon name="stop" size={16} />{t("add.stopRecording")}</button>
          </div>
        {:else if studio.line}
          <div class="actions" role="toolbar" aria-label={t("studio.lines")}>
            {#each LINES as { id, name } (id)}<button aria-pressed={studio.line === id} onclick={() => studio.showLine(id)}>{t(name)}</button>{/each}
            <span class="what how">{t("studio.hintLines")}</span>
            {#if selected}<button class="dots" aria-label={t("studio.moreActions")} title={t("studio.moreActions")} onclick={(event) => openMenu(event, more)}><Icon name="more" size={18} /></button>{/if}
            <button class="dots" aria-label={t("action.close")} title={t("action.close")} onclick={() => studio.showLine(null)}><Icon name="close" size={16} /></button>
          </div>
        {:else if selected}
          <div class="actions" role="toolbar" aria-label={t("studio.actions")}>
            <span class="what num">{studio.range ? label(span, 0.01) : tn("studio.pieces", studio.clips.size)}</span>
            {#if studio.range}
              <button onclick={() => studio.delete()} title="Del" aria-label={t("studio.takeOut")}><Icon name="trash" size={17} /><span class="word">{t("studio.takeOut")}</span></button>
              <button onclick={() => studio.keepOnly()} aria-label={t("studio.keepOnly")}><Icon name="check" size={17} /><span class="word">{t("studio.keepOnly")}</span></button>
              <button onclick={() => studio.silence()} title="Shift Del" aria-label={t("studio.silence")}><Icon name="speakerOff" size={17} /><span class="word">{t("studio.silence")}</span></button>
            {:else}
              <button onclick={() => studio.delete()} title="Del" aria-label={t("action.delete")}><Icon name="trash" size={17} /><span class="word">{t("action.delete")}</span></button>
              <button onclick={() => studio.duplicate()} title="{ctrl}D" aria-label={t("sound.duplicate")}><Icon name="copy" size={17} /><span class="word">{t("sound.duplicate")}</span></button>
              <button onclick={() => studio.split()} title="S" aria-label={t("studio.split")}><Icon name="scissors" size={17} /><span class="word">{t("studio.split")}</span></button>
            {/if}
            <button onclick={adjust} aria-label={t("studio.effects")}><Icon name="wand" size={17} /><span class="word">{t("studio.effects")}</span></button>
            <span class="loud">
              <button aria-label={t("studio.quieter")} title={t("studio.quieter")} onclick={() => gain(1 / 1.25)}><Icon name="minus" size={16} /></button>
              <Icon name="speaker" size={17} />
              <button aria-label={t("studio.louder")} title={t("studio.louder")} onclick={() => gain(1.25)}><Icon name="plus" size={16} /></button>
            </span>
            <button class="dots" aria-label={t("studio.moreActions")} title={t("studio.moreActions")} onclick={(event) => openMenu(event, more)}><Icon name="more" size={18} /></button>
          </div>
        {:else}
          <p class="hint">{studio.pointed === "name" ? t("studio.hintNames") : t("studio.hint")}</p>
        {/if}
      </div>
    {:else if studio.loaded}
      <div class="empty">
        <h1>{t("studio.emptyTitle")}</h1>
        <p class="dim">{t("studio.emptyAbout")}</p>
        <div class="starters">
          {@render starter("folder", "#ffcb4a", t("studio.addFile"), t("studio.addFileAbout"), addFiles)}
          {@render starter("mic", "#ff7d68", t("studio.record"), t("studio.recordAbout"), () => studio.record())}
          {@render starter("copy", "#82da88", t("studio.paste"), t("studio.pasteAbout"), () => studio.paste())}
        </div>
        {#if projects.some((item) => item.duration && item.id !== studio.project?.id)}
          <h2>{t("studio.goOn")}</h2>
          <div class="recent">
            {#each projects.filter((item) => item.duration && item.id !== studio.project?.id).slice(0, 8) as item (item.id)}
              <button class="btn" onclick={() => studio.open(item.id)}><Icon name="wave" size={17} /><span class="clip" dir="auto">{item.name || t("studio.untitled")}</span><span class="dim num">{label(item.duration, 1)}</span></button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </section>

  <aside class={{ closed: !studio.panelOpen }}>
    <button class="handle" aria-expanded={studio.panelOpen} aria-controls="panel" aria-label={panelName} title="{panelName} (P)" onclick={(event) => (event.currentTarget.blur(), studio.showPanel(studio.panelOpen ? null : studio.panel))}><Icon name="back" size={16} /></button>
    <div class="panel" id="panel" inert={!studio.panelOpen}>
      <div class="tabs" role="tablist">
        <button role="tab" aria-selected={studio.panel === "sounds"} onclick={() => (studio.panel = "sounds")}>{t("tab.sounds")}</button>
        <button role="tab" aria-selected={studio.panel === "adjust"} disabled={studio.empty} onclick={() => (studio.panel = "adjust")}>{t("studio.adjust")}</button>
        <button role="tab" aria-selected={studio.panel === "dj"} disabled={studio.empty} onclick={() => (studio.panel = "dj")}>{t("studio.dj")}</button>
      </div>
      <!-- Kept, so that a search is still there after a look at the adjustments. -->
      <div class="tab" hidden={studio.panel !== "sounds"}><Library target={() => timeline?.target() ?? (studio.empty && studio.carried && studio.carried.x < innerWidth - 340 ? { at: 0, track: null } : null)} /></div>
      {#if studio.panel === "adjust"}<div class="tab"><Adjust /></div>{/if}
      {#if studio.panel === "dj"}<div class="tab"><DjPanel /></div>{/if}
    </div>
  </aside>
</div>

{#if studio.carried?.title}
  <div class="carried" style:left="{studio.carried.x}px" style:top="{studio.carried.y}px" style:background={studio.carried.color}><span class="clip" dir="auto">{studio.carried.title}</span></div>
{/if}
{#if saving}<SaveSheet onclose={() => (saving = false)} />{/if}

<style>
  .page {
    overflow: hidden;
    flex: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
  }
  section {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 4px 0 0 18px;
    container: work / inline-size;
  }
  .bar {
    display: flex;
    align-items: center;
    flex: none;
    gap: 6px 14px;
    padding: 4px 14px 12px 0;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 0 1 220px;
    min-width: 90px;
    height: 34px;
    padding: 0 8px;
    margin-inline-start: -8px;
    border-radius: 10px;
    font-size: 16px;
    font-weight: 680;
  }
  button.title:hover {
    background: var(--raised);
  }
  .group {
    display: flex;
    flex: none;
  }
  .tool.on {
    background: var(--solid);
    color: var(--on-solid);
  }
  .dj {
    flex: none;
    gap: 6px;
    padding: 0 12px 0 9px;
    font-weight: 680;
  }
  .dj.on {
    background: var(--accent);
    color: var(--ink);
  }
  .tool.hot {
    background: #ff7d68;
    color: var(--ink);
  }
  .transport {
    display: flex;
    align-items: center;
    justify-content: center;
    flex: 1;
    gap: 6px;
  }
  .play {
    display: grid;
    place-items: center;
    width: 42px;
    height: 42px;
    border-radius: 50%;
    background: var(--accent);
    color: var(--ink);
    transition: transform 0.12s var(--ease);
  }
  .play:hover {
    transform: scale(1.06);
  }
  .play:active {
    transform: scale(0.94);
  }
  .play:disabled {
    opacity: 0.4;
    pointer-events: none;
  }
  .time {
    display: grid;
    min-width: 74px;
    margin-inline-start: 4px;
    line-height: 1.15;
  }
  .time b {
    font-size: 17px;
    font-weight: 680;
  }
  .time small {
    font-size: 11.5px;
    color: var(--dim);
  }
  .save {
    display: flex;
    flex: none;
    gap: 2px;
  }
  .save .btn:first-child {
    border-start-end-radius: 4px;
    border-end-end-radius: 4px;
  }
  .save .arrow {
    padding: 0 6px;
    border-start-start-radius: 4px;
    border-end-start-radius: 4px;
  }
  /* Two rows where one is not enough: what is used all the time stays on top. */
  @container work (max-width: 800px) {
    .bar {
      flex-wrap: wrap;
      gap: 4px 10px;
      padding-bottom: 8px;
    }
    .bar .title {
      flex: 1 1 90px;
    }
    .transport {
      flex: none;
    }
    .save {
      flex: 1;
      justify-content: flex-end;
    }
    .bar::after {
      content: "";
      order: 1;
      width: 100%;
    }
    .group,
    .dj,
    .bar > :global(.chip) {
      order: 2;
    }
    .zoom {
      margin-inline-start: auto;
    }
  }
  @container work (max-width: 700px) {
    .word,
    .how {
      display: none;
    }
  }
  .foot {
    display: grid;
    place-items: center;
    flex: none;
    height: 62px;
    padding-inline-end: 14px;
  }
  @media (max-height: 600px) {
    .foot {
      height: 52px;
    }
  }
  .hint {
    font-size: 13px;
    color: var(--faint);
    text-align: center;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 46px;
    padding: 0 6px;
    border-radius: 15px;
    background: var(--raised);
    box-shadow: var(--shadow);
    animation: rise 0.18s var(--ease);
  }
  .actions button {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 34px;
    padding: 0 11px;
    border-radius: 10px;
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
  }
  .actions button:hover {
    background: var(--hover);
  }
  .actions [aria-pressed="true"],
  .actions [aria-pressed="true"]:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .actions .btn.main:hover {
    background: var(--solid);
  }
  .what {
    padding: 0 8px 0 10px;
    font-size: 13px;
    font-weight: 600;
    color: var(--dim);
    white-space: nowrap;
  }
  .how {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .loud {
    display: flex;
    align-items: center;
    color: var(--dim);
  }
  .loud button,
  .actions .dots {
    padding: 0 8px;
    color: var(--text);
  }
  .busy {
    gap: 12px;
    padding: 0 18px;
    font-weight: 600;
  }
  .level {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #ff7d68;
    transition: transform 0.08s;
  }
  .spin {
    animation: spin 0.9s linear infinite reverse;
  }
  .empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: safe center;
    gap: 10px;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 30px 50px 12px;
    text-align: center;
  }
  .empty h2 {
    margin-top: 26px;
  }
  .starters {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 190px));
    gap: 10px;
    margin-top: 18px;
  }
  .starter {
    display: grid;
    align-content: start;
    gap: 3px;
    min-height: 152px;
    padding: 16px;
    border-radius: 20px;
    background: var(--pane);
    transition: background 0.12s, transform 0.14s var(--ease);
  }
  .starter:hover {
    background: var(--raised);
  }
  .starter:active {
    transform: scale(0.98);
  }
  .starter span {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    margin-bottom: 10px;
    border-radius: 15px;
    color: var(--ink);
  }
  .starter strong {
    font-size: 15px;
    font-weight: 660;
  }
  .starter small {
    font-size: 13px;
    line-height: 1.35;
    color: var(--dim);
  }
  .recent {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    max-width: 640px;
  }
  .recent .btn {
    max-width: 260px;
  }
  aside {
    --wide: 324px;
    position: relative;
    display: flex;
    flex: none;
    width: var(--wide);
    min-height: 0;
    transition: margin 0.26s var(--ease);
  }
  .closed {
    margin-inline-end: calc(-1 * var(--wide));
  }
  .panel {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    border-start-start-radius: 22px;
    background: var(--pane);
  }
  .handle {
    position: absolute;
    z-index: 2;
    inset-inline-start: -17px;
    top: calc(50% - 34px);
    display: grid;
    place-items: center;
    width: 18px;
    height: 68px;
    border-start-start-radius: 11px;
    border-end-start-radius: 11px;
    background: var(--raised);
    color: var(--dim);
    transition: background 0.12s, color 0.12s;
  }
  /* Easier to hit than it looks. */
  .handle::after {
    content: "";
    position: absolute;
    inset: -10px -4px;
  }
  .closed .handle {
    color: var(--text);
  }
  .handle:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .handle > :global(svg) {
    transition: rotate 0.26s var(--ease);
    rotate: 180deg;
  }
  .closed .handle > :global(svg),
  :global([dir="rtl"]) .handle > :global(svg) {
    rotate: 0deg;
  }
  :global([dir="rtl"]) .closed .handle > :global(svg) {
    rotate: 180deg;
  }
  .tabs {
    display: flex;
    flex: none;
    gap: 18px;
    padding: 14px 18px 12px;
  }
  .tabs button {
    font-size: 16px;
    font-weight: 680;
    color: var(--faint);
  }
  .tabs button:hover {
    color: var(--dim);
  }
  .tabs button[aria-selected="true"] {
    color: var(--text);
  }
  .tabs button:disabled {
    opacity: 0.5;
    pointer-events: none;
  }
  .tab {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .tab > :global(*) {
    min-width: 0;
  }
  .tab[hidden] {
    display: none;
  }
  .carried {
    position: fixed;
    z-index: 90;
    display: flex;
    max-width: 220px;
    margin: 10px 0 0 12px;
    padding: 7px 12px;
    border-radius: 11px;
    color: var(--ink);
    font-size: 13px;
    font-weight: 640;
    box-shadow: var(--shadow);
    pointer-events: none;
  }
  @media (max-width: 1180px) {
    aside {
      --wide: 280px;
    }
    .bar {
      gap: 6px;
    }
    .title {
      flex-basis: 150px;
    }
    .actions button {
      padding: 0 8px;
      gap: 5px;
      font-size: 13px;
    }
  }
</style>
