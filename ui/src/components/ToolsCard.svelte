<script lang="ts">
  import { onMount } from "svelte";
  import { call, listen } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { attempt } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  let { onready, bare = false }: { onready: () => void; bare?: boolean } = $props();
  let progress = $state<number | null>(null);

  onMount(() => {
    const stop = listen("tools", (value) => (progress = value));
    return () => stop.then((off) => off());
  });

  async function install() {
    progress = 0;
    const status = await attempt(call("install_tools"));
    progress = null;
    if (status?.ready) onready();
  }
</script>

<div class={["card", { bare }]}>
  {#if !bare}<h2>{t("tools.title")}</h2>{/if}
  <p class="dim">{t("tools.about")}</p>
  {#if progress === null}
    <button class="btn main" onclick={install}><Icon name="download" />{t("tools.install")}</button>
  {:else}
    <div class="bar" role="progressbar" aria-valuenow={Math.round(progress * 100)} aria-valuemin="0" aria-valuemax="100" aria-label={t("tools.install")}>
      <i style:width="{progress * 100}%"></i>
    </div>
  {/if}
</div>

<style>
  .card {
    display: grid;
    justify-items: start;
    gap: 10px;
    max-width: 560px;
    padding: 24px;
    border-radius: 22px;
    background: var(--pane);
  }
  .bare {
    padding: 0 0 6px;
    background: none;
  }
  .btn {
    margin-top: 6px;
  }
  .bar {
    width: 100%;
    height: 10px;
    margin: 14px 0 6px;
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
