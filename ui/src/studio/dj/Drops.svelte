<script lang="ts">
  // Tension, a breath of silence, and the hit.
  import { untrack } from "svelte";
  import { DROPS } from "../../dj/api";
  import { DROP_COLORS, DROP_ICONS } from "../../dj/choices";
  import { clock, t, tn, type Key } from "../../lib/i18n.svelte";
  import Icon from "../../components/Icon.svelte";
  import Toggle from "../../components/Toggle.svelte";
  import { studio } from "../studio.svelte";
  import { dj } from "./dj.svelte";
  import Lengths from "./Lengths.svelte";
  import Looks from "./Looks.svelte";
  import { dropName } from "./looks";
  import Said from "./Said.svelte";

  $effect(() => {
    void studio.tracks;
    // Not while something is being dragged.
    const soon = setTimeout(() => dj.look(), 300);
    return () => clearTimeout(soon);
  });

  // Nothing can build up before the very beginning, so somebody who has not chosen a place gets the best one.
  $effect(() => {
    if (!dj.moments?.length || untrack(() => studio.cursor > 0 || studio.playing || dj.drops)) return;
    studio.cursor = dj.moments.reduce((best, moment) => (moment.score > best.score ? moment : best)).at;
  });

  const looks = $derived(DROPS.map((id) => ({ id, name: dropName(id), about: t(`dj.dropNote.${id}` as Key), icon: DROP_ICONS[id], color: DROP_COLORS[id] })));
  const last = $derived(dj.drops);
  const busy = $derived(studio.busy === "studio.dj.dropping");
  const facts = $derived.by(() => {
    if (!last) return [];
    const { at, beats, notes, jumped } = last.made;
    return [
      tn("studio.dj.said.drop", beats, { time: clock(at) }),
      notes.includes("noBeat") ? t("studio.dj.said.noGrid") : null,
      notes.includes("shorter") ? t("studio.dj.said.shorter") : null,
      jumped ? t("studio.dj.said.jumped") : null,
    ].filter((fact) => fact !== null);
  });

  function goTo(at: number) {
    studio.stop();
    studio.cursor = at;
    studio.view.show(Math.max(0, at - 12), at + 12);
  }
</script>

{#if last}
  <Said {facts} />
  <div class="place">
    <span class="grow">{t("studio.dj.move")}</span>
    <!-- Time runs from left to right in every language. -->
    <span class="steps" dir="ltr">
      <button class="btn icon small" aria-label={t("studio.dj.earlier")} title={t("studio.dj.earlier")} disabled={busy} onclick={() => dj.moveDrop(-1)}><Icon name="back" size={16} /></button>
      <b class="num">{clock(last.made.at)}</b>
      <button class="btn icon small later" aria-label={t("studio.dj.later")} title={t("studio.dj.later")} disabled={busy} onclick={() => dj.moveDrop(1)}><Icon name="back" size={16} /></button>
    </span>
  </div>
{:else}
  <p class="about">{t("studio.dj.dropAbout")}</p>
  <div class="place">
    <span class="grow">{t("studio.dj.here")}</span>
    <b class="num">{clock(studio.cursor)}</b>
  </div>
  {#if dj.moments?.length}
    <div class="moments" role="group" aria-label={t("studio.dj.moments")}>
      <h4>{t("studio.dj.moments")}</h4>
      <div>
        {#each dj.moments.slice(0, 6) as { at } (at)}
          <button class="num" aria-pressed={Math.abs(studio.cursor - at) < 0.05} onclick={() => goTo(at)}><Icon name="flag" size={15} />{clock(at)}</button>
        {/each}
      </div>
    </div>
  {/if}
{/if}

<h4>{t("studio.dj.dropKinds")}</h4>
<Looks label={t("studio.dj.dropKinds")} items={looks} value={last?.wish.kind ?? null} {busy} onpick={(kind) => dj.drop(kind)} />
<Lengths choices={[4, 8, 16]} value={last?.made.beats ?? dj.beats} onpick={(beats) => (last ? dj.changeDrop({ beats }) : (dj.beats = beats))} />
<label class="switch"><span class="grow">{t("studio.dj.jump")}</span><Toggle on={last?.made.jumped ?? dj.jump} label={t("studio.dj.jump")} onchange={(jump) => (last ? dj.changeDrop({ jump }) : (dj.jump = jump))} /></label>
{#if last}<button class="btn" onclick={() => (dj.another = true)}><Icon name="plus" />{t("studio.dj.another")}</button>{/if}

<style>
  .place {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 6px 8px 6px 13px;
    border-radius: 14px;
    background: var(--raised);
    font-size: 14px;
    font-weight: 600;
  }
  .steps {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .later {
    transform: rotate(180deg);
  }
  .place b {
    min-width: 46px;
    padding: 0 5px;
    font-size: 16px;
    font-weight: 720;
    text-align: center;
  }
  .place .btn {
    background: var(--hover);
  }
  .moments {
    display: grid;
    gap: 8px;
  }
  .moments div {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .moments button {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 11px 0 9px;
    border-radius: 10px;
    background: var(--raised);
    font-size: 13.5px;
    font-weight: 640;
  }
  .moments button:hover {
    background: var(--hover);
  }
  .moments button[aria-pressed="true"] {
    background: #ffcb4a;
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
