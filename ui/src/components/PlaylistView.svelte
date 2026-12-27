<script lang="ts">
  // One playlist, in place of the pads.
  import type { Playlist, Sound } from "../lib/api";
  import { t, tn } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { PALETTE } from "../lib/palette";
  import { addToQueue, changePlaylist, placesOf, playPlaylist, playlistMenu, totalTime } from "../lib/queue.svelte";
  import { app, press, toast } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";
  import SortList from "./SortList.svelte";
  import Track from "./Track.svelte";

  let { playlist, soundMenu }: { playlist: Playlist; /** What a sound offers everywhere else. */ soundMenu: (sound: Sound) => MenuItem[] } = $props();

  type Place = { key: number; item: Sound };
  // A name for each place that stays with its sound while the list changes.
  let keys: { id: string; key: number }[] = [];
  let nextKey = 0;
  const places = $derived.by(() => {
    const free = [...keys];
    keys = playlist.sounds.map((id) => {
      const at = free.findIndex((entry) => entry.id === id);
      return at < 0 ? { id, key: nextKey++ } : free.splice(at, 1)[0];
    });
    const now = keys;
    return placesOf(playlist).map(({ key, item }): Place & { at: number } => ({ key: now[key].key, at: key, item }));
  });
  const sounds = $derived(places.map(({ item }) => item));

  function move(place: { at: number }, before: { at: number } | null) {
    const rest: (string | null)[] = [...playlist.sounds];
    const [id] = rest.splice(place.at, 1, null);
    rest.splice(before?.at ?? rest.length, 0, id);
    // The keys move along, so that of two equal sounds the right one is moved.
    const [key] = keys.splice(place.at, 1, { id: "", key: -1 });
    keys.splice(before?.at ?? keys.length, 0, key);
    keys = keys.filter((entry) => entry.key >= 0);
    changePlaylist(playlist.id, { sounds: rest.filter((id) => id !== null) });
  }

  async function remove(place: { at: number; item: Sound }) {
    const before = playlist.sounds;
    keys.splice(place.at, 1);
    if (!(await changePlaylist(playlist.id, { sounds: before.toSpliced(place.at, 1) }))) return;
    toast(t("playlist.removed", { title: place.item.title }), {
      action: { label: t("action.undo"), run: () => changePlaylist(playlist.id, { sounds: before }) },
    });
  }

  const placeMenu = (place: { at: number; item: Sound }): MenuItem[] => [
    { label: t("playlist.playFrom"), icon: "play", run: () => playPlaylist(playlist, place.at) },
    { label: t("playlist.remove"), icon: "close", run: () => remove(place) },
    ...soundMenu(place.item).map((item, at) => (at === 0 ? { ...item, divided: true } : item)),
  ];
</script>

<SortList
  --side="16px"
  items={places}
  height={58}
  label={playlist.name}
  title={({ item }) => t("sound.play", { title: item.title })}
  onactivate={(place) => playPlaylist(playlist, place.at)}
  onmove={move}
  onremove={remove}
  onmenu={(event, place, atPointer) => openMenu(event, () => placeMenu(place), atPointer)}
>
  {#snippet header()}
    <div class="top">
      <button class="disc" style:background={PALETTE[playlist.color % PALETTE.length]} aria-label={t("playlist.edit")} title={t("playlist.edit")} onclick={() => (app.sheet = { type: "playlist", playlist })}>
        {#if playlist.emoji}{playlist.emoji}{:else}<Icon name="playlist" size={52} />{/if}
      </button>
      <div class="grow">
        <h1 dir="auto">{playlist.name}</h1>
        <p class="dim num">{tn("sounds.count", sounds.length)}{#if sounds.length}, {totalTime(sounds)}{/if}</p>
        <div class="buttons">
          <button class="btn main" disabled={!sounds.length} onclick={() => playPlaylist(playlist, null, false)}><Icon name="play" />{t("playlist.play")}</button>
          <button class="btn" disabled={!sounds.length} title={t("playlist.shuffle")} onclick={() => playPlaylist(playlist, null, true)}><Icon name="shuffle" /><span class="word">{t("playlist.shuffle")}</span></button>
          <button class="btn icon" disabled={!sounds.length} aria-label={t("queue.add")} title={t("queue.add")} onclick={() => addToQueue(sounds.map((sound) => sound.id))}><Icon name="queueAdd" /></button>
          <button class="btn icon" aria-label={t("playlist.options")} title={t("playlist.options")} onclick={(event) => openMenu(event, () => playlistMenu(playlist))}><Icon name="more" /></button>
        </div>
      </div>
    </div>
  {/snippet}
  {#snippet row(place)}<Track sound={place.item} wide />{/snippet}
  {#snippet actions(place)}
    <button class="btn icon small bare" tabindex="-1" aria-label="{t('sound.play', { title: place.item.title })}: {t('playlist.once')}" title={t("playlist.once")} onclick={() => press(place.item)}><Icon name="bolt" /></button>
    <button class="btn icon small bare last" tabindex="-1" aria-label="{t('playlist.remove')}: {place.item.title}" title={t("playlist.remove")} onclick={() => remove(place)}><Icon name="close" size={16} /></button>
  {/snippet}
  {#snippet empty()}
    <div class="nothing"><h2>{t("playlist.empty")}</h2><p class="dim">{t("playlist.emptyHint")}</p></div>
  {/snippet}
</SortList>

<style>
  .top {
    display: flex;
    align-items: center;
    gap: 22px;
    padding: 8px 8px 20px;
  }
  .disc {
    display: grid;
    place-items: center;
    flex: none;
    width: 128px;
    height: 128px;
    border-radius: 28px;
    color: var(--ink);
    font-size: 68px;
    transition: transform 0.16s var(--ease);
  }
  .disc:hover {
    transform: scale(1.03) rotate(-2deg);
  }
  h1 {
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  :global([dir="rtl"]) h1 {
    text-align: right;
  }
  .buttons {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }
  .last {
    margin-inline-end: 6px;
  }
  .btn.small.bare {
    opacity: 0;
  }
  .btn.small.bare:hover {
    background: var(--hover);
  }
  :global(.row):hover > .btn.small.bare,
  :global(.row):focus-within > .btn.small.bare {
    opacity: 1;
  }
  .nothing {
    display: grid;
    justify-items: center;
    gap: 6px;
    padding: 40px 20px;
    text-align: center;
  }
  @container (max-width: 520px) {
    .disc {
      width: 92px;
      height: 92px;
      border-radius: 22px;
      font-size: 48px;
    }
    .word {
      display: none;
    }
  }
</style>
