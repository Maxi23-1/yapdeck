<script lang="ts">
  import type { Collection, Id } from "../lib/api";
  import { call } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { app, attempt } from "../lib/state.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import Hotkey from "./Hotkey.svelte";
  import KindPicker from "./KindPicker.svelte";
  import Modal from "./Modal.svelte";
  import Swatches from "./Swatches.svelte";

  let { collection, adding = [], onclose }: { collection: Collection | null; adding?: Id[]; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let draft = $state({
    name: collection?.name ?? "",
    color: collection?.color ?? app.collections.length % 12,
    emoji: collection?.emoji ?? null,
    hotkey: collection?.hotkey ?? null,
  });

  async function save() {
    const patch = { ...$state.snapshot(draft), name: draft.name.trim() };
    if (!patch.name) return;
    if (collection) {
      await attempt(call("update_collection", { id: collection.id, patch }));
    } else {
      const made = await attempt(call("create_collection", { name: patch.name, color: patch.color, emoji: patch.emoji }));
      if (made && patch.hotkey) await attempt(call("update_collection", { id: made.id, patch: { hotkey: patch.hotkey } }));
      if (made && adding.length) await attempt(call("assign", { ids: adding, collection: made.id, on: true }));
    }
    onclose();
  }
</script>

<Modal title={collection ? t("collection.edit") : t("collection.new")} width={collection ? 460 : 520} {onclose}>
  <div class="form">
    {#if !collection}<KindPicker kind="collection" color={draft.color} {adding} />{/if}
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field" dir="auto" placeholder={t("collection.name")} aria-label={t("collection.name")} bind:value={draft.name} onkeydown={(event) => event.key === "Enter" && save()} autofocus />
    <Swatches value={draft.color} onchange={(color) => (draft.color = color ?? 0)} />
    <EmojiPicker value={draft.emoji} onchange={(emoji) => (draft.emoji = emoji)} />
    <div>
      <span>{t("collection.hotkey")}</span>
      <Hotkey value={draft.hotkey} label={t("collection.hotkey")} owner={collection?.id} onchange={(hotkey) => (draft.hotkey = hotkey)} />
    </div>
  </div>
  {#snippet footer()}
    <button class="btn bare" onclick={onclose}>{t("action.cancel")}</button>
    <button class="btn main" disabled={!draft.name.trim()} onclick={save}>{collection ? t("action.save") : t("action.create")}</button>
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
  span {
    display: block;
    margin-bottom: 7px;
    font-size: 13px;
    font-weight: 600;
  }
</style>
