<script lang="ts">
  import type { Id, Playlist } from "../lib/api";
  import { call } from "../lib/bridge";
  import { t, tn } from "../lib/i18n.svelte";
  import { changePlaylist } from "../lib/queue.svelte";
  import { app, attempt, toast } from "../lib/state.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import Modal from "./Modal.svelte";
  import Swatches from "./Swatches.svelte";

  let { playlist, adding = [], onclose }: { playlist: Playlist | null; adding?: Id[]; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let draft = $state({
    name: playlist?.name ?? "",
    color: playlist?.color ?? (app.playlists.length * 5 + 6) % 12,
    emoji: playlist?.emoji ?? null,
  });

  async function save() {
    const { color, emoji } = draft;
    const name = draft.name.trim();
    if (!name) return;
    onclose();
    if (playlist) return void changePlaylist(playlist.id, { name, color, emoji });
    const made = await attempt(call("create_playlist", { name, color, emoji, sounds: adding }));
    if (!made) return;
    if (adding.length) toast(tn("playlist.added", adding.length, { name }));
    else (app.shelf = made.id), (app.page = "sounds");
  }
</script>

<Modal title={playlist ? t("playlist.edit") : t("playlist.new")} width={460} {onclose}>
  <div class="form">
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field" dir="auto" placeholder={t("playlist.name")} aria-label={t("playlist.name")} bind:value={draft.name} onkeydown={(event) => event.key === "Enter" && save()} autofocus />
    <Swatches value={draft.color} onchange={(color) => (draft.color = color ?? 0)} />
    <EmojiPicker value={draft.emoji} onchange={(emoji) => (draft.emoji = emoji)} />
    {#if adding.length}<p class="dim">{tn("playlist.starts", adding.length)}</p>{/if}
  </div>
  {#snippet footer()}
    <button class="btn bare" onclick={onclose}>{t("action.cancel")}</button>
    <button class="btn main" disabled={!draft.name.trim()} onclick={save}>{playlist ? t("action.save") : t("action.create")}</button>
  {/snippet}
</Modal>

<style>
  .form {
    display: grid;
    gap: 18px;
  }
  .field {
    height: 46px;
    font-size: 17px;
    font-weight: 620;
  }
</style>
