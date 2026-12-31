<script lang="ts">
  // The effect chain, for live voices and for sound files alike.
  import type { EffectConfig, ParamSpec } from "../lib/api";
  import { copied, copyEffects, joined, PLAIN } from "../lib/copied.svelte";
  import { chainOf } from "../lib/effects";
  import { maybe, number, t } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { app } from "../lib/state.svelte";
  import CopyEffects from "./CopyEffects.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Select from "./Select.svelte";
  import Slider from "./Slider.svelte";
  import Toggle from "./Toggle.svelte";

  let {
    chain,
    onchange,
    onparam,
    ontoggle,
    inviting = false,
    looks = true,
    whole = false,
  }: {
    chain: EffectConfig[];
    /** Effects were added, removed or moved. */
    onchange: (chain: EffectConfig[]) => void;
    /** `done` is false while a slider is still being dragged. */
    onparam: (effect: number, param: string, value: number, done: boolean) => void;
    ontoggle: (effect: number, on: boolean) => void;
    /** Lays all effects out while there is none yet, for whoever has never made a voice. */
    inviting?: boolean;
    /** Offers whole combinations as well. */
    looks?: boolean;
    /** There is more to it than the chain, so whoever uses this copies and pastes by itself. */
    whole?: boolean;
  } = $props();

  const GROUPS: Record<string, IconName> = {
    Pitch: "wave",
    Tone: "sliders",
    Space: "ear",
    Movement: "loop",
    Dirt: "bolt",
    Voice: "mic",
    Dynamics: "sort",
    Atmosphere: "headphones",
  };

  const spec = (kind: string) => app.effectByKind.get(kind);
  const effectName = (kind: string) => maybe(`effect.${kind}`, spec(kind)?.name ?? kind);
  const paramName = (param: ParamSpec) => maybe(`param.${param.name}`, param.name);
  const read = (effect: EffectConfig, param: ParamSpec) => effect.params[param.id] ?? param.default;

  function show(param: ParamSpec, value: number): string {
    const digits = param.step >= 1 ? 0 : param.step >= 0.1 ? 1 : 2;
    if (param.unit === "Hz" && value >= 1000) return `${number(value / 1000, 1)} kHz`;
    const sign = param.min < 0 && value > 0 ? "+" : "";
    return `${sign}${number(value, digits)}${param.unit === "%" ? "%" : param.unit ? ` ${param.unit}` : ""}`;
  }

  function add(kind: string) {
    const params = Object.fromEntries(spec(kind)!.params.map((param) => [param.id, param.default]));
    onchange([...chain, { kind, enabled: true, params }]);
  }

  /** Whole combinations, the ones that sounds can have. */
  const readyMade = $derived({
    label: t("chain.readyMade"),
    icon: "wand" as IconName,
    items: app.clipPresets
      .map((preset) => ({ label: maybe(`clip.${preset.id}`, preset.name), more: chainOf(preset.edit) }))
      .filter((preset) => preset.more.length)
      .map(({ label, more }) => ({ label, run: () => onchange([...chain, ...more]) })),
  });

  const groups = $derived([
    ...(looks ? [readyMade] : []),
    ...Object.entries(GROUPS)
      .map(([group, icon]) => ({
        label: maybe(`group.${group}`, group),
        icon,
        items: app.effects
          .filter((effect) => effect.group === group)
          .map((effect) => ({ label: effectName(effect.kind), run: () => add(effect.kind) })),
      }))
      .filter((group) => group.items.length),
  ]);
  const addMenu = (): MenuItem[] => groups;

  function move(from: number, to: number) {
    if (to < 0 || to >= chain.length || from === to) return;
    const next = [...chain];
    next.splice(to, 0, ...next.splice(from, 1));
    onchange(next);
  }

  let dragged = $state<number | null>(null);

  function grab(index: number, start: PointerEvent) {
    const handle = start.currentTarget as HTMLElement;
    handle.setPointerCapture(start.pointerId);
    dragged = index;
    const onmove = (event: PointerEvent) => {
      const card = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-effect]");
      const over = card ? Number(card.dataset.effect) : dragged!;
      if (over !== dragged) {
        move(dragged!, over);
        dragged = over;
      }
    };
    const end = () => {
      handle.removeEventListener("pointermove", onmove);
      dragged = null;
    };
    handle.addEventListener("pointermove", onmove);
    handle.addEventListener("pointerup", end, { once: true });
    handle.addEventListener("pointercancel", end, { once: true });
  }
</script>

{#if !whole && (chain.length || copied())}
  <div class="top"><CopyEffects sound={{ ...PLAIN, effects: chain }} onpaste={(held) => onchange(joined(chain, chainOf(held), held.single))} /></div>
{/if}
{#if inviting && !chain.length}
  <div class="all">
    {#each groups as group (group.icon)}
      <div>
        <h3><Icon name={group.icon} size={17} />{group.label}</h3>
        {#each group.items as effect, at (at)}<button class="chip" onclick={effect.run}><Icon name="plus" size={14} />{effect.label}</button>{/each}
      </div>
    {/each}
  </div>
{:else}
  <div class="chain">
    {#each chain as effect, index (index)}
      {const info = $derived(spec(effect.kind))}
      <article class={{ off: !effect.enabled, dragged: dragged === index }} data-effect={index}>
        <header>
          <button
            class="grip"
            aria-label={t("chain.move", { name: effectName(effect.kind) })}
            onpointerdown={(event) => grab(index, event)}
            onkeydown={(event) => {
              if (event.key === "ArrowLeft" || event.key === "ArrowUp") move(index, index - 1);
              if (event.key === "ArrowRight" || event.key === "ArrowDown") move(index, index + 1);
            }}><Icon name="grip" size={17} /></button
          >
          <h3 class="grow clip" title={info?.about}>{effectName(effect.kind)}</h3>
          <button class="copy" aria-label={t("effects.copyOne", { name: effectName(effect.kind) })} title={t("effects.copyOne", { name: effectName(effect.kind) })} onclick={() => copyEffects({ effects: [effect] }, true)}>
            <Icon name="copy" size={15} />
          </button>
          <button class="remove" aria-label={t("chain.remove", { name: effectName(effect.kind) })} onclick={() => onchange(chain.filter((_, at) => at !== index))}>
            <Icon name="close" size={15} />
          </button>
          <Toggle on={effect.enabled} label={effectName(effect.kind)} onchange={(on) => ontoggle(index, on)} />
        </header>
        {#each info?.params ?? [] as param (param.id)}
          {const value = $derived(read(effect, param))}
          <div class="param">
            {#if param.choices.length}
              <span class="name">{paramName(param)}</span>
              <Select
                label={paramName(param)}
                value={Math.round(value)}
                options={param.choices.map((choice, at) => ({ value: at, label: maybe(`choice.${choice}`, choice) }))}
                onchange={(next) => onparam(index, param.id, next, true)}
              />
            {:else}
              <span class="name">{paramName(param)}<b class="num">{show(param, value)}</b></span>
              <Slider
                label={paramName(param)}
                text={show(param, value)}
                {value}
                min={param.min}
                max={param.max}
                step={param.step}
                log={param.scale === "log"}
                reset={param.default}
                oninput={(next) => onparam(index, param.id, next, false)}
                onchange={(next) => onparam(index, param.id, next, true)}
              />
            {/if}
          </div>
        {/each}
      </article>
    {/each}
    <button class="add" onclick={(event) => openMenu(event, addMenu)}><Icon name="plus" size={22} />{t("chain.add")}</button>
  </div>
{/if}

<style>
  .top {
    margin-bottom: 10px;
  }
  .all {
    columns: 250px;
    column-gap: 12px;
  }
  .all div {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
    break-inside: avoid;
    margin-bottom: 12px;
    padding: 14px 16px 16px;
    border-radius: 18px;
    background: var(--card, var(--raised));
  }
  .all h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin-bottom: 4px;
  }
  .all .chip {
    gap: 6px;
    padding: 0 12px 0 9px;
    background: var(--hover);
  }
  .all .chip:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .chain {
    columns: 250px;
    column-gap: 12px;
  }
  article,
  .add {
    break-inside: avoid;
    margin-bottom: 12px;
    border-radius: 18px;
  }
  article {
    padding: 12px 16px 14px;
    background: var(--card, var(--raised));
    transition: opacity 0.15s;
  }
  .off .param {
    opacity: 0.4;
  }
  .dragged {
    outline: 2px solid var(--accent);
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 6px;
  }
  h3 {
    font-size: 15px;
    font-weight: 680;
  }
  .grip,
  .copy,
  .remove {
    display: grid;
    place-items: center;
    width: 22px;
    height: 28px;
    margin-inline-start: -6px;
    color: var(--faint);
    border-radius: 7px;
  }
  .grip {
    cursor: grab;
    touch-action: none;
  }
  .copy,
  .remove {
    opacity: 0;
  }
  article:hover :is(.copy, .remove),
  :is(.copy, .remove):focus-visible {
    opacity: 1;
  }
  .grip:hover,
  .copy:hover,
  .remove:hover {
    color: var(--text);
  }
  .param {
    margin-top: 8px;
  }
  .name {
    display: flex;
    justify-content: space-between;
    font-size: 13px;
    color: var(--dim);
  }
  .param :global(button) {
    margin-top: 5px;
    background: var(--hover);
  }
  b {
    color: var(--text);
    font-weight: 600;
  }
  .add {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 9px;
    width: 100%;
    height: 84px;
    border: 2px dashed var(--hover);
    color: var(--dim);
    font-weight: 620;
  }
  .add:hover {
    color: var(--text);
    border-color: var(--faint);
  }
</style>
