<script lang="ts">
  // Every place where one song meets the next, and the ways to get from one to the other.
  import { MIXES, type Joined } from "../../lib/api";
  import { number, t, tn } from "../../lib/i18n.svelte";
  import { paint } from "../../lib/palette";
  import Icon from "../../components/Icon.svelte";
  import Toggle from "../../components/Toggle.svelte";
  import { studio } from "../studio.svelte";
  import { dj } from "./dj.svelte";
  import Lengths from "./Lengths.svelte";
  import Looks from "./Looks.svelte";
  import { MIX_LOOKS, styleName } from "./looks";
  import Said from "./Said.svelte";
  import { isMixed, type Song } from "./songs";

  const LENGTHS = [4, 8, 16, 32];
  const looks = $derived(MIXES.map((id) => ({ id, name: styleName(id), about: t(`studio.dj.about.${id}`), ...MIX_LOOKS[id] })));
  const long = $derived(dj.rows.filter((row) => row.length > 2));
  const busy = $derived(studio.busy === "studio.dj.mixing");
  const colorOf = (song: Song) => paint(studio.tracks.find((track) => track.clips.some((clip) => clip.id === song.first.id))?.color ?? 0);
  const allDone = (row: Song[]) => dj.meetings.filter(([first]) => row.slice(0, -1).includes(first)).every((meeting) => dj.joinOf(meeting) >= 0);

  function facts(join: Joined, song: Song): string[] {
    const title = dj.title(song);
    const value = `${number(Math.abs(join.tempo - 1) * 100, 1)}%`;
    const changed = Math.abs(join.tempo - 1) >= 0.0005;
    const has = (note: Joined["notes"][number]) => join.notes.includes(note);
    return [
      has("noBeat") ? t("studio.dj.said.noBeat") : has("farTempo") ? t("studio.dj.said.farTempo") : tn("studio.dj.said.beats", join.beats),
      changed ? t(join.back ? (join.tempo > 1 ? "studio.dj.said.fasterBack" : "studio.dj.said.slowerBack") : join.tempo > 1 ? "studio.dj.said.faster" : "studio.dj.said.slower", { title, value }) : null,
      join.best ? t("studio.dj.said.best") : has("skipped") ? t("studio.dj.said.skipped") : null,
      Math.abs(join.level) >= 1 ? t(join.level > 0 ? "studio.dj.said.louder" : "studio.dj.said.quieter") : null,
      has("shorter") && !has("farTempo") ? t("studio.dj.said.shorter") : null,
    ].filter((fact) => fact !== null);
  }
</script>

{#if !dj.meetings.length}
  <div class="nothing"><Icon name="cross" size={38} /><p>{t("studio.dj.needSongs")}</p></div>
{:else}
  {#each long as row (row[0].first.id)}
    {#if !allDone(row)}<button class="go" disabled={busy} onclick={() => dj.mixAll(row)}><Icon name="wand" size={20} />{tn("studio.dj.mixAll", row.length)}</button>{/if}
  {/each}
  {#if !long.length && dj.done?.kind !== "mix"}<p class="about">{t("studio.dj.mixAbout")}</p>{/if}

  {#each dj.meetings as meeting (meeting[0].first.id + meeting[1].first.id)}
    {const at = $derived(dj.joinOf(meeting))}
    {const join = $derived(dj.done?.kind === "mix" ? dj.done.made[at] : undefined)}
    {const open = $derived(!!join && dj.active === at)}
    <section>
      <div class={["pair", { open }]} style:--color={join ? MIX_LOOKS[join.style].color : null}>
        <button class="songs" aria-expanded={open} disabled={!join} onclick={() => ((dj.active = at), dj.again())}>
          {#each meeting as song, place (place)}<span><i style:background={colorOf(song)}></i><b class="clip" dir="auto">{dj.title(song)}</b></span>{/each}
        </button>
        {#if join}<span class="style" title={styleName(join.style)}><Icon name={MIX_LOOKS[join.style].icon} size={20} /></span>
        {:else}<button class={["btn small", { main: !isMixed(meeting) }]} disabled={busy} onclick={() => dj.mix(meeting)}>{t(isMixed(meeting) ? "studio.dj.mixAgain" : "studio.dj.mixThem")}</button>{/if}
      </div>
      {#if join && open}
        <Said facts={facts(join, meeting[1])} />
        <Looks label={t("dj.styles")} items={looks} value={join.style} {busy} onpick={(style) => dj.changeMix(at, { style })} />
        <Lengths choices={LENGTHS} value={join.beats} onpick={(beats) => dj.changeMix(at, { beats })} />
        <label class="switch"><span class="grow">{t("studio.dj.best")}</span><Toggle on={join.best} label={t("studio.dj.best")} onchange={(best) => dj.changeMix(at, { best })} /></label>
        {#if Math.abs(join.tempo - 1) >= 0.0005}
          <label class="switch"><span class="grow">{t("studio.dj.back")}</span><Toggle on={join.back} label={t("studio.dj.back")} onchange={(back) => dj.changeMix(at, { back })} /></label>
        {/if}
      {/if}
    </section>
  {/each}
{/if}

<style>
  section {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .pair {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 10px 9px 12px;
    border-radius: 16px;
    background: var(--raised);
  }
  .songs {
    flex: 1;
    display: grid;
    gap: 3px;
    min-width: 0;
    text-align: start;
  }
  .songs:disabled {
    pointer-events: none;
  }
  .songs span {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: 13.5px;
  }
  .songs b {
    font-weight: 620;
  }
  .songs i {
    flex: none;
    width: 9px;
    height: 9px;
    border-radius: 50%;
  }
  .style {
    display: grid;
    place-items: center;
    flex: none;
    width: 38px;
    height: 38px;
    border-radius: 12px;
    background: var(--color);
    color: var(--ink);
  }
  .switch {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 14px;
    font-weight: 600;
  }
</style>
