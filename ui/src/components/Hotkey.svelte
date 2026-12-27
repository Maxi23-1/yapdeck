<script lang="ts">
  import { call } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { fromKeyboard, fromMouse, keyOwner, keyParts } from "../lib/keys";
  import Icon from "./Icon.svelte";

  let {
    value,
    label,
    owner,
    onchange,
  }: {
    value: string | null;
    label: string;
    /** Id of the thing this key belongs to, so it does not warn about itself. */
    owner?: string;
    onchange: (hotkey: string | null) => void;
  } = $props();

  let recording = $state(false);
  const clash = $derived(value ? keyOwner(value, owner) : null);

  function record(on: boolean) {
    recording = on;
    // Otherwise pressing a key that is already taken would play its sound.
    call("suspend_hotkeys", { on }).catch(() => {});
  }

  function finish(hotkey: string | null) {
    record(false);
    onchange(hotkey);
  }

  function onkeydown(event: KeyboardEvent) {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.code === "Escape") return record(false);
    if (event.code === "Backspace" || event.code === "Delete") return finish(null);
    const hotkey = fromKeyboard(event);
    if (hotkey) finish(hotkey);
  }

  function onmousedown(event: MouseEvent) {
    if (!recording) return;
    const hotkey = fromMouse(event);
    if (!hotkey) return;
    event.preventDefault();
    finish(hotkey);
  }
</script>

<svelte:window onkeydowncapture={onkeydown} onmousedowncapture={onmousedown} />

<div class="hotkey">
  <button class={["value", { recording }]}
    aria-label="{label}: {value ? keyParts(value).join(' ') : t('hotkey.none')}"
    onclick={() => record(!recording)}
    onblur={() => recording && record(false)}
  >
    {#if recording}
      <span class="clip">{t("hotkey.press")}</span>
    {:else if value}
      {#each keyParts(value) as part, at (at)}<span class="key">{part}</span>{/each}
    {:else}
      <span class="dim words">{t("hotkey.set")}</span>
    {/if}
  </button>
  {#if value && !recording}
    <button class="clear" aria-label={t("hotkey.clear")} onclick={() => onchange(null)}>
      <Icon name="close" size={14} />
    </button>
  {/if}
</div>
{#if clash && !recording}
  <p class="clash">{t("hotkey.shared", { name: clash })}</p>
{/if}

<style>
  .hotkey {
    display: flex;
    align-items: center;
    height: 38px;
    border-radius: 11px;
    background: var(--raised);
    min-width: 150px;
  }
  .value {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 5px;
    height: 100%;
    padding: 0 12px;
    border-radius: inherit;
    font-weight: 560;
  }
  .words {
    line-height: 1.15;
  }
  .hotkey:hover {
    background: var(--hover);
  }
  .hotkey:hover .key {
    background: var(--raised);
  }
  .recording {
    background: var(--accent);
    color: var(--ink);
  }
  .clear {
    display: grid;
    place-items: center;
    width: 32px;
    height: 100%;
    color: var(--dim);
  }
  .clear:hover {
    color: var(--text);
  }
  .clash {
    margin-top: 6px;
    font-size: 12.5px;
    color: var(--dim);
  }
</style>
