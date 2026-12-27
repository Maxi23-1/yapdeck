<script lang="ts">
  import { onMount } from "svelte";
  import type { Sound } from "../lib/api";
  import { call } from "../lib/bridge";
  import { t } from "../lib/i18n.svelte";
  import { fromKeyboard, fromMouse, keyOwner, keyParts } from "../lib/keys";
  import { patchSound } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { sound, onclose }: { sound: Sound; onclose: () => void } = $props();

  let listening = $state(false);
  /** Modifiers that are down, shown while the rest of the hotkey is on its way. */
  let held = $state<string[]>([]);
  const clash = $derived(sound.hotkey ? keyOwner(sound.hotkey, sound.id) : null);

  function listen(on: boolean) {
    if (on === listening) return;
    listening = on;
    held = [];
    // Otherwise pressing a key that is already taken would play its sound.
    call("suspend_hotkeys", { on }).catch(() => {});
  }

  onMount(() => {
    listen(true);
    return () => listen(false);
  });

  function finish(hotkey: string | null) {
    const taken = hotkey && keyOwner(hotkey, sound.id);
    listen(false);
    if (hotkey !== sound.hotkey) patchSound(sound.id, { hotkey });
    if (!taken) onclose();
  }

  function onkey(event: KeyboardEvent) {
    if (!listening) return;
    event.preventDefault();
    event.stopPropagation();
    held = [event.ctrlKey && "Ctrl", event.shiftKey && "Shift", event.altKey && "Alt", event.metaKey && "Meta"].filter((key) => !!key) as string[];
    // The key that chose this in the menu may still be down.
    if (event.type === "keyup" || event.repeat) return;
    if (event.code === "Escape") return onclose();
    if (event.code === "Backspace" || event.code === "Delete") return finish(null);
    const hotkey = fromKeyboard(event);
    if (hotkey) finish(hotkey);
  }

  function onmousedown(event: MouseEvent) {
    const hotkey = listening && fromMouse(event);
    if (!hotkey) return;
    event.preventDefault();
    event.stopPropagation();
    finish(hotkey);
  }
</script>

<!-- Keys pressed in another window are not for this one, and there the hotkeys should work. -->
<svelte:window onkeydowncapture={onkey} onkeyupcapture={onkey} onmousedowncapture={onmousedown} onblur={() => listen(false)} />

<Modal title={t("hotkey.for", { title: sound.title })} width={420} {onclose}>
  <button class={["well", { listening }]} onclick={() => listen(true)}>
    {#if listening && held.length}
      <span class="keys">{#each keyParts(held.join("+")) as part, at (at)}<kbd>{part}</kbd>{/each}<b>+</b></span>
    {:else if listening}
      <strong>{t("hotkey.press")}</strong>
      {#if sound.hotkey}<span class="keys now">{#each keyParts(sound.hotkey) as part, at (at)}<kbd>{part}</kbd>{/each}</span>{/if}
    {:else if sound.hotkey}
      <span class="keys">{#each keyParts(sound.hotkey) as part, at (at)}<kbd>{part}</kbd>{/each}</span>
    {:else}
      <strong>{t("hotkey.set")}</strong>
    {/if}
  </button>
  {#if clash}
    <p class="clash"><Icon name="warning" size={17} />{t("hotkey.shared", { name: clash })}</p>
  {/if}
  {#if listening}<p class="dim small-text hint">{t("hotkey.hint")}</p>{/if}

  <div class="foot">
    {#if sound.hotkey}<button class="btn bare" onclick={() => finish(null)}><Icon name="trash" size={17} />{t("hotkey.clear")}</button>{/if}
    <span class="grow"></span>
    {#if !listening}<button class="btn main" onclick={onclose}>{t("action.close")}</button>{/if}
  </div>
</Modal>

<style>
  .well {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 12px;
    width: 100%;
    min-height: 132px;
    padding: 18px;
    border-radius: 18px;
    background: var(--raised);
  }
  .listening {
    background: var(--accent);
    color: var(--ink);
  }
  strong {
    font-size: 21px;
    font-weight: 720;
    letter-spacing: -0.02em;
  }
  .keys {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 7px;
  }
  b {
    font-size: 20px;
    opacity: 0.6;
  }
  kbd {
    display: grid;
    place-items: center;
    min-width: 46px;
    height: 46px;
    padding: 0 13px;
    border-radius: 13px;
    background: var(--hover);
    box-shadow: inset 0 -3px 0 rgb(0 0 0 / 0.16);
    font: inherit;
    font-size: 18px;
    font-weight: 680;
    white-space: nowrap;
  }
  .listening kbd {
    background: rgb(255 255 255 / 0.4);
  }
  .now kbd {
    min-width: 26px;
    height: 26px;
    padding: 0 8px;
    border-radius: 8px;
    box-shadow: none;
    font-size: 13px;
  }
  .hint {
    margin-top: 12px;
    text-align: center;
  }
  .clash {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    margin-top: 14px;
    font-weight: 600;
    text-align: center;
  }
  .foot {
    display: flex;
    margin: 18px -8px -8px;
  }
  .foot:not(:has(button)) {
    display: none;
  }
</style>
