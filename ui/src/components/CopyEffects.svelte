<script lang="ts">
  // Takes the effects of one thing to another: from a sound to a voice, from a piece to a song.
  import type { Snippet } from "svelte";
  import { copied, copyEffects, isPlain, type Copied, type Sounding } from "../lib/copied.svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let {
    sound,
    onpaste,
    wide = false,
    children,
  }: {
    sound: Sounding;
    onpaste: (held: Copied) => void;
    /** The buttons share the whole row, for narrow panels. */
    wide?: boolean;
    children?: Snippet;
  } = $props();

  const held = $derived(copied());
</script>

{#if children || !isPlain(sound) || held}
  <div class={["line", { wide }]}>
    {@render children?.()}
    {#if !wide}<span class="grow"></span>{/if}
    {#if !isPlain(sound)}<button title={t("effects.copyAbout")} onclick={() => copyEffects(sound)}><Icon name="copy" size={16} /><span class="clip">{t("effects.copy")}</span></button>{/if}
    {#if held}<button title={t("effects.pasteAbout")} onclick={() => onpaste(held)}><Icon name="download" size={16} /><span class="clip">{t("effects.paste")}</span></button>{/if}
  </div>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 32px;
  }
  .line > :global(:is(h2, h4)) {
    margin: 0;
  }
  button {
    display: flex;
    align-items: center;
    flex: none;
    gap: 7px;
    height: 32px;
    padding: 0 12px;
    border-radius: 10px;
    background: var(--raised);
    font-size: 13px;
    font-weight: 620;
  }
  .wide button {
    flex: 1 1 0;
    justify-content: center;
    min-width: 0;
    padding: 0 8px;
  }
  .wide button > :global(svg) {
    display: none;
  }
  button:hover {
    background: var(--hover);
  }
</style>
