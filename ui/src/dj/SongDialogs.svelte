<script lang="ts">
  import Editor from "../components/Editor.svelte";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";
  import { call } from "../lib/bridge";
  import { t, tn } from "../lib/i18n.svelte";
  import { attempt } from "../lib/state.svelte";
  import type { DjSong } from "./api";
  import { decks, replace } from "./decks.svelte";
  import { dialog, remove } from "./songMenu.svelte";

  const open = $derived(dialog.open);
  const close = () => (dialog.open = null);
  const song = $derived(open && open.type !== "delete" ? decks.byId.get(open.id) : undefined);
  const going = $derived(open?.type === "delete" ? open.ids.map((id) => decks.byId.get(id)).filter((song): song is DjSong => !!song) : []);
  const downloads = $derived(going.filter((song) => song.place.type === "own").length);

  let title = $state("");
  let artist = $state("");
  let busy = $state(false);
  $effect(() => {
    if (open?.type !== "rename") return;
    const now = decks.byId.get(open.id);
    [title, artist] = [now?.title ?? "", now?.artist ?? ""];
  });

  async function rename(event: SubmitEvent) {
    event.preventDefault();
    if (!song || !title.trim()) return;
    const saved = await attempt(call("dj_rename", { id: song.id, title: title.trim(), artist: artist.trim() || null }));
    if (!saved) return;
    replace(saved);
    close();
  }

  async function confirm() {
    busy = true;
    await remove(going.map((song) => song.id));
    busy = false;
    close();
  }
</script>

{#if open?.type === "edit" && song}
  <Editor {song} onclose={close} onsaved={replace} />
{:else if open?.type === "rename" && song}
  <Modal title={t("action.rename")} width={440} onclose={close}>
    <form id="rename" onsubmit={rename}>
      <!-- svelte-ignore a11y_autofocus -->
      <label>{t("dj.title")}<input class="field" dir="auto" bind:value={title} autofocus /></label>
      <label>{t("dj.artist")}<input class="field" dir="auto" bind:value={artist} /></label>
    </form>
    {#snippet footer()}
      <button class="btn bare" onclick={close}>{t("action.cancel")}</button>
      <button class="btn main" form="rename" disabled={!title.trim()}>{t("action.save")}</button>
    {/snippet}
  </Modal>
{:else if open?.type === "delete" && going.length}
  <Modal title={going.length === 1 ? t("dj.deleteOne", { title: going[0].title }) : tn("dj.deleteMany", going.length)} width={460} onclose={close}>
    <p>
      {#if downloads === going.length}{t("dj.deleteDownload")}{:else if downloads}{t("dj.deleteSome")}{:else if going.every((song) => song.place.type === "sound")}{t("dj.deleteSound")}{:else}{t("dj.deleteFile")}{/if}
    </p>
    {#snippet footer()}
      <button class="btn bare" onclick={close}>{t("action.cancel")}</button>
      <button class="btn danger" disabled={busy} onclick={confirm}><Icon name="trash" />{t("action.delete")}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  form {
    display: grid;
    gap: 14px;
  }
  label {
    display: grid;
    gap: 6px;
    color: var(--dim);
    font-size: 13px;
    font-weight: 600;
  }
  .field {
    color: var(--text);
    font-size: 15px;
    font-weight: 500;
  }
  .danger,
  .danger:hover {
    background: #ff8a7a;
    color: var(--ink);
  }
</style>
