<script lang="ts">
  import { onMount } from "svelte";
  import { call, listen } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { app, attempt } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let progress = $state<number | null>(null);

  onMount(() => {
    const stop = listen("updating", (value) => (progress = value));
    return () => stop.then((off) => off());
  });

  /** On success the app closes and comes back, so only a failure gets past the call. */
  async function install() {
    progress = 0;
    await attempt(call("install_update"));
    progress = null;
    if (app.portable) onclose();
  }
</script>

<Modal title={t("update.title", { version: app.update?.version ?? "" })} width={480} onclose={() => progress === null && onclose()}>
  {#if app.update?.notes}<p class="notes" dir="auto">{app.update.notes}</p>{/if}
  <p class="dim">{app.portable ? t("update.portable") : progress === null ? t("update.about") : t("update.working")}</p>
  {#if progress !== null && !app.portable}
    <div class="bar" role="progressbar" aria-valuenow={Math.round(progress * 100)} aria-valuemin="0" aria-valuemax="100" aria-label={t("update.now")}>
      <i style:width="{progress * 100}%"></i>
    </div>
  {/if}
  {#snippet footer()}
    <button class="btn bare" disabled={progress !== null} onclick={onclose}>{t("update.later")}</button>
    <button class="btn main" disabled={progress !== null} onclick={install}><Icon name="download" />{t(app.portable ? "update.download" : "update.now")}</button>
  {/snippet}
</Modal>

<style>
  .notes {
    margin-bottom: 14px;
    line-height: 1.6;
    white-space: pre-line;
    user-select: text;
  }
  .bar {
    height: 10px;
    margin-top: 16px;
    border-radius: 9px;
    background: var(--hover);
    overflow: hidden;
  }
  i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transition: width 0.2s;
  }
</style>
