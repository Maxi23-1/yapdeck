<script lang="ts">
  // A collection somebody shared: a look inside, then adding it.
  import type { Id, Pack } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, number, t, tn } from "../lib/i18n.svelte";
  import { paint } from "../lib/palette";
  import { app, attempt, describe, toast } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { path, pack, onclose }: { path: string; pack: Pack; onclose: () => void } = $props();

  let job = $state<Id | null>(null);
  let collection: Id | null = null;
  let starting = $state(false);
  const illustrated = $derived(pack.sounds.some((sound) => sound.emoji));
  const progress = $derived(job && app.imports?.job === job ? app.imports : null);

  async function add() {
    starting = true;
    const added = await attempt(call("add_pack", { path }));
    starting = false;
    if (!added) return;
    collection = added.collection;
    if (added.job) return (job = added.job);
    toast(t("pack.known"));
    show();
  }

  function show() {
    if (collection) app.shelf = collection;
    app.page = "sounds";
    onclose();
  }

  $effect(() => {
    if (!progress?.finished || progress.failed.length) return;
    toast(tn("import.done", progress.done));
    show();
  });
</script>

<Modal title={t("pack.title")} width={520} {onclose}>
  <div class="cover">
    <span class="tile" style:background={paint(pack.color)}>{#if pack.emoji}{pack.emoji}{:else}<Icon name="folder" size={30} />{/if}</span>
    <div class="grow">
      <h1 dir="auto">{pack.name}</h1>
      <p class="dim num">{tn("sounds.count", pack.sounds.length)} · {number(pack.size / 1048576, 1)} MB</p>
    </div>
  </div>
  {#if progress}
    <div class="bar" role="progressbar" aria-valuenow={progress.done} aria-valuemax={progress.total} aria-label={t("pack.title")}><i style:width="{(progress.done / Math.max(1, progress.total)) * 100}%"></i></div>
    <p class="dim clip" dir="auto">{progress.finished ? tn("import.done", progress.done - progress.failed.length) : t("import.working", { done: progress.done, total: progress.total })}</p>
    {#if progress.failed.length}
      <h2>{tn("import.failed", progress.failed.length)}</h2>
      <ul>
        {#each progress.failed as item, at (at)}<li><span class="grow clip" dir="auto">{item.title}</span><span class="dim small-text">{describe(item.error)}</span></li>{/each}
      </ul>
    {/if}
  {:else}
    <ul>
      {#each pack.sounds as sound, at (at)}
        <li>{#if illustrated}<span class="emoji">{sound.emoji ?? ""}</span>{/if}<span class="grow clip" dir="auto">{sound.title}</span><span class="dim small-text num">{clock(sound.duration)}</span></li>
      {/each}
    </ul>
  {/if}

  {#snippet footer()}
    {#if progress?.finished}
      <button class="btn main" onclick={show}>{t("import.show")}</button>
    {:else if job}
      <button class="btn" onclick={onclose}>{t("import.background")}</button>
    {:else}
      <button class="btn bare" onclick={onclose}>{t("action.cancel")}</button>
      <button class="btn main" disabled={starting || !pack.sounds.length} onclick={add}>{tn("import.start", pack.sounds.length)}</button>
    {/if}
  {/snippet}
</Modal>

<style>
  .cover {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-bottom: 18px;
  }
  .cover h1 {
    overflow-wrap: anywhere;
  }
  .tile {
    display: grid;
    place-items: center;
    flex: none;
    width: 72px;
    height: 72px;
    border-radius: 20px;
    color: var(--ink);
    font-size: 36px;
    line-height: 1;
  }
  .bar {
    height: 14px;
    margin: 4px 0 12px;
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
  h2 {
    margin: 22px 0 6px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 40px;
    border-bottom: 1px solid var(--line);
    content-visibility: auto;
    contain-intrinsic-size: 440px 40px;
  }
  li:last-child {
    border: 0;
  }
  .emoji {
    width: 24px;
    text-align: center;
    font-size: 18px;
  }
</style>
