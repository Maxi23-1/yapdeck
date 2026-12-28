<script lang="ts">
  // The user's own sounds on top of the mix, on the beat.
  import type { Id, Sound } from "../lib/api";
  import { call } from "../lib/bridge";
  import Icon from "../components/Icon.svelte";
  import { t } from "../lib/i18n.svelte";
  import { app, attempt, soundColor } from "../lib/state.svelte";
  import { act, decks } from "./decks.svelte";

  let { onhide }: { onhide: () => void } = $props();

  /** Longer ones are songs, not pads. */
  const LONGEST = 30;
  let shelf = $state<Id | null>(null);
  let onBeat = $state(true);

  const short = $derived(app.sounds.filter((sound) => sound.duration <= LONGEST));
  const shelves = $derived(app.collections.filter((collection) => short.some((sound) => sound.collections.includes(collection.id))));
  const shown = $derived.by(() => {
    if (shelf) return short.filter((sound) => sound.collections.includes(shelf!));
    // Without a choice, those that are used the most.
    return [...short].sort((a, b) => Number(b.favorite) - Number(a.favorite) || b.plays - a.plays).slice(0, 60);
  });
  const playing = $derived(new Set(decks.state.pads));

  const play = (sound: Sound) => attempt(call("dj_pad", { id: sound.id, onBeat }));

  function keys(event: KeyboardEvent) {
    const number = /^F([1-9]|1[0-2])$/.exec(event.key);
    const sound = number && shown[Number(number[1]) - 1];
    if (!sound || event.repeat || app.sheet) return;
    event.preventDefault();
    play(sound);
  }
</script>

<svelte:window onkeydown={keys} />

<section>
  <div class="bar">
    <button class="chip" aria-pressed={shelf === null} onclick={() => (shelf = null)}>{t("dj.mostUsed")}</button>
    <div class="shelves">
      {#each shelves as collection (collection.id)}
        <button class="chip" aria-pressed={shelf === collection.id} onclick={() => (shelf = collection.id)}>{collection.emoji ?? ""} {collection.name}</button>
      {/each}
    </div>
    <button class="chip" aria-pressed={onBeat} title={t("dj.onBeatAbout")} onclick={() => (onBeat = !onBeat)}>{t("dj.onBeat")}</button>
    <button class="btn small" disabled={!playing.size} onclick={() => act({ do: "stopPads" })}>{t("action.stopAll")}</button>
    <button class="btn icon small bare" aria-label={t("dj.hide")} title={t("dj.hide")} onclick={onhide}><Icon name="chevron" /></button>
  </div>
  <div class="pads">
    {#each shown as sound, at (sound.id)}
      <button class={{ on: playing.has(sound.id) }} style:--color={soundColor(sound)} onpointerdown={(event) => event.button === 0 && play(sound)} onkeydown={(event) => event.key === "Enter" && play(sound)}>
        {#if sound.emoji}<span>{sound.emoji}</span>{/if}<strong class="clip" dir="auto">{sound.title}</strong>{#if at < 12}<kbd>F{at + 1}</kbd>{/if}
      </button>
    {:else}
      <p class="dim">{t("dj.noPads")}</p>
    {/each}
  </div>
</section>

<style>
  section {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    border-radius: 18px;
    background: var(--pane);
    overflow: hidden;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
    padding: 9px 9px 7px;
  }
  .bar .chip {
    height: 32px;
  }
  .shelves {
    display: flex;
    flex: 1;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .pads {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    align-content: start;
    gap: 7px;
    flex: 1;
    min-height: 0;
    padding: 2px 9px 10px;
    overflow: auto;
  }
  .pads button {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    min-width: 0;
    padding: 0 10px 0 12px;
    border-radius: 12px;
    background: color-mix(in srgb, var(--color) 82%, var(--pane));
    color: var(--ink);
    transition: transform 0.1s var(--ease);
  }
  .pads button:active,
  .on {
    background: var(--color);
    transform: scale(0.96);
  }
  .pads strong {
    flex: 1;
    font-weight: 640;
  }
  kbd {
    font: 700 11px inherit;
    font-family: inherit;
    opacity: 0.55;
  }
  p {
    padding: 14px;
  }
</style>
