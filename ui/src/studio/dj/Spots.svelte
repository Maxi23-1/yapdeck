<script lang="ts">
  // Buttons on the timeline: where two songs meet, and where a drop would sound good.
  import { clock, t } from "../../lib/i18n.svelte";
  import { openMenu } from "../../lib/menu.svelte";
  import Icon from "../../components/Icon.svelte";
  import { GAP, RULER, STRIP } from "../draw";
  import { studio } from "../studio.svelte";
  import { dj } from "./dj.svelte";
  import { MIX_LOOKS, styleName } from "./looks";
  import { mixItems } from "./menu";

  let { top, lane }: { top: number; lane: number } = $props();

  const { view } = studio;
  const SIZE = 30;
  const xOf = (at: number) => (at - view.from) * view.scale;
  const isSeen = (x: number) => x > SIZE / 2 && x < view.width - SIZE / 2;

  const joins = $derived.by(() => {
    let last = -Infinity;
    return dj.meetings.flatMap((meeting) => {
      const [first, second] = meeting;
      const at = dj.joinOf(meeting);
      const made = at >= 0 && dj.done?.kind === "mix" ? dj.done.made[at] : null;
      const x = xOf(made ? (made.from + made.to) / 2 : (first.end + second.start) / 2);
      const y = RULER + first.row * (lane + GAP) - top + STRIP + (lane - STRIP) / 2;
      // Too close together, only some of them could be hit.
      if (!isSeen(x) || y < RULER + SIZE / 2 || y > view.height - SIZE / 2 || x - last < SIZE + 6) return [];
      last = x;
      return [{ meeting, at, made, x, y }];
    });
  });
  const open = $derived(studio.panelOpen && studio.panel === "dj");
  const flags = $derived(open && dj.tool === "drop" ? (dj.moments ?? []).slice(0, 6).map(({ at }) => ({ at, x: xOf(at) })).filter(({ x }) => isSeen(x)) : []);

  function press(join: (typeof joins)[number]) {
    dj.show("mix");
    if (!join.made) return void dj.mix(join.meeting);
    dj.active = join.at;
    dj.again();
  }
</script>

{#each joins as join (join.meeting[0].first.id + join.meeting[1].first.id)}
  {const name = $derived(join.made ? styleName(join.made.style) : t("studio.dj.mixInto", { title: dj.title(join.meeting[1]) }))}
  <button class={["join", { made: join.made }]} style:left="{join.x}px" style:top="{join.y}px" style:--color={join.made ? MIX_LOOKS[join.made.style].color : null} aria-label={name} title={name} disabled={studio.busy === "studio.dj.mixing"} onclick={() => press(join)} oncontextmenu={(event) => openMenu(event, () => mixItems(join.meeting), true)}>
    <Icon name={join.made ? MIX_LOOKS[join.made.style].icon : "cross"} size={18} />
  </button>
{/each}
{#each flags as { at, x } (at)}
  <button class="flag" style:left="{x}px" aria-label="{t('studio.dj.moments')}: {clock(at)}" title="{t('studio.dj.moments')}: {clock(at)}" onclick={() => (studio.stop(), (studio.cursor = at))}><Icon name="flag" size={15} /></button>
{/each}

<style>
  button {
    position: absolute;
    display: grid;
    place-items: center;
    color: var(--ink);
  }
  .join {
    width: 30px;
    height: 30px;
    margin: -15px 0 0 -15px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 2px 10px rgb(0 0 0 / 0.35);
    transition: transform 0.14s var(--ease), background 0.16s;
  }
  .join:hover {
    transform: scale(1.18);
  }
  .join:active {
    transform: scale(0.94);
  }
  .made {
    background: var(--color);
  }
  .flag {
    top: 2px;
    width: 24px;
    height: 22px;
    margin-left: -12px;
    border-radius: 8px;
    background: #ffcb4a;
  }
  .flag:hover {
    background: #ffd977;
  }
</style>
