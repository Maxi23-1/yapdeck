<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import type { DetectedApp } from "../lib/api";
  import { call, pickFiles } from "../lib/bridge";
  import { clock, t, tn } from "../lib/i18n.svelte";
  import { openPaths } from "../lib/paths";
  import { app, attempt, watchLevels } from "../lib/state.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import { PALETTE } from "../lib/palette";

  let { onclose }: { onclose: () => void } = $props();

  let found = $state.raw<DetectedApp[]>([]);
  let recording = $state(false);
  let seconds = $state(0);
  let timer: ReturnType<typeof setInterval>;
  let unwatch: (() => void) | null = null;

  onMount(async () => (found = (await call("detect_apps").catch(() => [])) ?? []));
  onDestroy(() => {
    clearInterval(timer);
    unwatch?.();
    if (recording) call("stop_recording").then((draft) => call("drop_draft", { id: draft.id })).catch(() => {});
  });

  async function files() {
    const paths = await pickFiles({ many: true, filters: [{ name: t("add.audio"), extensions: ["mp3", "wav", "ogg", "opus", "flac", "m4a", "aac", "webm", "mp4", "aiff", "yappack"] }] });
    if (paths.length) openPaths(paths);
  }

  async function folder() {
    const paths = await pickFiles({ folder: true });
    if (paths.length) openPaths(paths);
  }

  async function fromApp(item: DetectedApp) {
    const files = await attempt(call("read_list", { path: item.path }));
    if (files) app.sheet = { type: "files", files, title: item.app };
  }

  async function record() {
    if (!recording) {
      if ((await attempt(call("start_recording").then(() => true))) !== true) return;
      recording = true;
      seconds = 0;
      unwatch = watchLevels();
      timer = setInterval(() => (seconds += 0.1), 100);
      return;
    }
    clearInterval(timer);
    recording = false;
    unwatch?.();
    unwatch = null;
    const draft = await attempt(call("stop_recording"));
    if (draft) app.sheet = { type: "draft", draft };
  }
</script>

{#snippet option(icon: IconName, color: number, title: string, about: string, run: () => void)}
  <button class="option" onclick={run}>
    <span style:background={PALETTE[color]}><Icon name={icon} size={24} /></span>
    <strong>{title}</strong>
    <small>{about}</small>
  </button>
{/snippet}

<Modal title={t("add.title")} width={680} {onclose}>
  {#if recording}
    <div class="recording">
      <div class="level" style:transform="scale({1 + Math.min(1, app.levels.mic * 1.6) * 0.5})"></div>
      <span class="num">{clock(seconds)}</span>
      <button class="btn main big" onclick={record}><Icon name="stop" />{t("add.stopRecording")}</button>
    </div>
  {:else}
    <div class="options">
      {@render option("search", 9, t("add.online"), t("add.onlineAbout"), () => ((app.page = "discover"), onclose()))}
      {@render option("link", 2, t("add.link"), t("add.linkAbout"), () => ((app.page = "discover"), onclose()))}
      {@render option("upload", 6, t("add.files"), t("add.filesAbout"), files)}
      {@render option("folder", 4, t("add.folder"), t("add.folderAbout"), folder)}
      {@render option("mic", 0, t("add.record"), t("add.recordAbout"), record)}
      {#each found as item (item.path)}
        {@render option("download", 8, t("add.fromApp", { app: item.app }), tn("sounds.count", item.count), () => fromApp(item))}
      {/each}
    </div>
    <p class="dim small-text">{t("add.drop")}</p>
  {/if}
</Modal>

<style>
  .options {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 10px;
    margin-bottom: 16px;
  }
  .option {
    display: grid;
    align-content: start;
    gap: 3px;
    min-height: 158px;
    padding: 16px;
    border-radius: 20px;
    background: var(--raised);
    transition: background 0.12s, transform 0.14s var(--ease);
  }
  .option:hover {
    background: var(--hover);
  }
  .option:active {
    transform: scale(0.98);
  }
  .option span {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    margin-bottom: 12px;
    border-radius: 15px;
    color: var(--ink);
  }
  strong {
    font-size: 15px;
    font-weight: 660;
  }
  small {
    font-size: 13px;
    line-height: 1.35;
    color: var(--dim);
  }
  .recording {
    display: grid;
    justify-items: center;
    gap: 26px;
    padding: 50px 0 30px;
    font-size: 34px;
    font-weight: 720;
  }
  .level {
    width: 84px;
    height: 84px;
    border-radius: 50%;
    background: #ff7d68;
    transition: transform 0.08s;
  }
</style>
