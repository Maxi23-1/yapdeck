<script module lang="ts">
  /** Outlives the panel: a long job goes on if the selection is closed meanwhile. */
  const job = $state({ done: 0, total: 0 });
</script>

<script lang="ts">
  import type { ClipEdit, Collection, PlayMode, Sound } from "../lib/api";
  import { call } from "../lib/bridge";
  import { maybe, number, t, tn } from "../lib/i18n.svelte";
  import { app, describe, soundColor, toast } from "../lib/state.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import Icon from "./Icon.svelte";
  import Select from "./Select.svelte";
  import Slider from "./Slider.svelte";
  import Swatches from "./Swatches.svelte";
  import Toggle from "./Toggle.svelte";

  let {
    sounds,
    collection,
    all,
    onall,
    onchange,
    onassign,
    onnew,
    onduplicate,
    onexport,
    onremove,
    ondelete,
    onclose,
  }: {
    /** At least one. */
    sounds: Sound[];
    /** The one on screen, if any. */
    collection: Collection | null;
    /** Everything on screen is selected already. */
    all: boolean;
    onall: () => void;
    onchange: (patch: Partial<Sound>) => void;
    onassign: (collection: Collection, on: boolean) => void;
    onnew: () => void;
    onduplicate: () => Promise<void>;
    onexport: () => void;
    /** Out of the collection on screen. */
    onremove: () => void;
    ondelete: () => void;
    onclose: () => void;
  } = $props();

  let picking = $state(false);
  let volume = $state<number | null>(null);
  let copying = $state(false);

  /** What all the sounds have in common, or undefined if they differ. */
  function common<T>(read: (sound: Sound) => T): T | undefined {
    const first = read(sounds[0]);
    return sounds.every((sound) => read(sound) === first) ? first : undefined;
  }

  const color = $derived(common((sound) => sound.color));
  const emoji = $derived(common((sound) => sound.emoji));
  const mode = $derived(common((sound) => sound.mode));
  const target = $derived(common((sound) => sound.target));
  const solo = $derived(common((sound) => sound.solo));
  const favorite = $derived(common((sound) => sound.favorite));
  const level = $derived(common((sound) => sound.volume));
  const average = $derived(sounds.reduce((sum, sound) => sum + sound.volume, 0) / sounds.length);

  const inside = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const sound of sounds) for (const id of sound.collections) counts.set(id, (counts.get(id) ?? 0) + 1);
    return counts;
  });

  function presence({ id }: Collection) {
    const count = inside.get(id) ?? 0;
    return count === sounds.length ? "true" : count ? "mixed" : "false";
  }

  // Effects

  const blank = (): ClipEdit => ({ start: 0, end: null, fade_in: 0, fade_out: 0, speed: 1, pitch: 0, reverse: false, effects: [] });

  /** The sound of an edit, whatever its trim. */
  const flavour = ({ speed, pitch, reverse, effects }: ClipEdit) =>
    JSON.stringify([speed, pitch, reverse, effects.map(({ kind, enabled, params }) => [kind, enabled !== false, Object.entries(params).sort()])]);
  const presets = $derived(new Map([[flavour(blank()), ""], ...app.clipPresets.map((item) => [flavour({ ...blank(), ...item.edit }), item.id] as const)]));
  /** Empty for none, and null for one made by hand, which has no name to show. */
  const effect = $derived(common((sound) => (sound.edit ? (presets.get(flavour(sound.edit)) ?? null) : "")) ?? null);

  async function applyEffect(id: string) {
    const base = { ...blank(), ...app.clipPresets.find((item) => item.id === id)?.edit };
    const ids = sounds.map((sound) => sound.id);
    Object.assign(job, { done: 0, total: ids.length });
    const ready = new Map<string, Sound>();
    const show = () => {
      if (!ready.size) return;
      app.sounds = app.sounds.map((sound) => ready.get(sound.id) ?? sound);
      ready.clear();
    };
    let changed = 0;
    let failure: unknown;
    let shownAt = performance.now();
    for (const id of ids) {
      const sound = app.byId.get(id);
      if (sound) {
        const { start, end, fade_in, fade_out } = sound.edit ?? blank();
        const edit = { ...structuredClone(base), start, end, fade_in, fade_out };
        try {
          ready.set(id, await call("apply_edit", { id, edit: JSON.stringify(edit) === JSON.stringify(blank()) ? null : edit }));
          changed++;
        } catch (error) {
          failure ??= error;
        }
      }
      job.done++;
      // Not after each one: every change goes through the whole library.
      if (performance.now() - shownAt > 300) {
        show();
        shownAt = performance.now();
      }
    }
    show();
    job.total = 0;
    if (failure) toast(describe(failure), { tone: "bad" });
    if (changed) toast(tn("sounds.changed", changed));
  }

  // Choices

  const MIXED = "mixed";
  type Mixed = typeof MIXED;
  const mixed = $derived({ value: MIXED as Mixed, label: t("bulk.mixed") });

  const modes = $derived<{ value: PlayMode | null | Mixed; label: string }[]>([
    ...(mode === undefined ? [mixed] : []),
    { value: null, label: t("mode.default", { mode: t(`mode.${app.settings.defaultMode}`) }) },
    ...(["restart", "toggle", "overlap", "hold", "loop"] as const).map((value) => ({ value, label: t(`mode.${value}`) })),
  ]);
  const targets = $derived<{ value: Sound["target"] | Mixed; label: string }[]>([
    ...(target === undefined ? [mixed] : []),
    { value: null, label: t("target.both") },
    { value: "others", label: t("target.others") },
    { value: "me", label: t("target.me") },
  ]);
  const effects = $derived([
    ...(effect === null ? [mixed] : []),
    { value: "", label: t("bulk.noEffect") },
    ...app.clipPresets.map((item) => ({ value: item.id, label: maybe(`clip.${item.id}`, item.name) })),
  ]);

  // The first ones chosen, with different colours before repeated ones, so that the stack tells more.
  const stack = $derived.by(() => {
    const seen = new Set<string>();
    const first: Sound[] = [];
    const rest: Sound[] = [];
    for (const sound of sounds) {
      const own = soundColor(sound);
      if (!seen.has(own)) first.push(sound);
      else if (rest.length < 5) rest.push(sound);
      seen.add(own);
      if (first.length === 5) break;
    }
    return [...first, ...rest].slice(0, 5);
  });
</script>

{#snippet differ()}<small>{t("bulk.mixed")}</small>{/snippet}

<aside aria-label={tn("sounds.selected", sounds.length)}>
  <div class="cover">
    <button class="close" aria-label={t("action.close")} onclick={onclose}><Icon name="close" /></button>
    <div class="stack" aria-hidden="true">
      {#each stack as sound, at (sound.id)}
        <i style:background={soundColor(sound)} style:--at={at - (stack.length - 1) / 2} style:z-index={stack.length - at}>{sound.emoji ?? ""}</i>
      {/each}
    </div>
  </div>
  <div class="head">
    <h2 class="grow">{tn("sounds.selected", sounds.length)}</h2>
    {#if !all}<button class="btn small" onclick={onall}>{t("sounds.selectAll")}</button>{/if}
  </div>

  <div class="scroll">
    <div class="item first">
      <span>{t("sound.collections")}</span>
      <div class="chips">
        {#each app.collections as item (item.id)}
          <button class="chip" aria-pressed={presence(item)} onclick={() => onassign(item, presence(item) !== "true")}>
            {#if item.emoji}<span>{item.emoji}</span>{/if}
            <span class="clip" dir="auto">{item.name}</span>
            {#if presence(item) === "mixed"}<span class="num part">{number(inside.get(item.id)!)}</span>{/if}
          </button>
        {/each}
        <button class="chip new" onclick={onnew}><Icon name="plus" size={15} />{t("collection.new")}</button>
      </div>
    </div>
    <div class="item">
      <span>{t("sound.color")}{#if color === undefined}{@render differ()}{/if}</span>
      <Swatches value={color} auto onchange={(value) => onchange({ color: value })} />
    </div>
    <div class="item">
      <div class="line">
        <span class="grow">{t("sound.emoji")}{#if emoji === undefined}{@render differ()}{/if}</span>
        <button class="emoji" aria-label={t("sound.emoji")} aria-expanded={picking} onclick={() => (picking = !picking)}>
          {#if emoji}{emoji}{:else}<Icon name="plus" size={17} />{/if}
        </button>
      </div>
      {#if picking}<EmojiPicker value={emoji === undefined ? "" : emoji} onchange={(value) => ((picking = false), onchange({ emoji: value }))} />{/if}
    </div>
    <div class="item">
      <span>
        {t("sound.volume")}
        {#if volume === null && level === undefined}{@render differ()}{:else}<b class="num">{Math.round((volume ?? average) * 100)}%</b>{/if}
      </span>
      <Slider
        label={t("sound.volume")}
        value={volume ?? average}
        max={2}
        boost
        reset={1}
        oninput={(value) => (volume = value)}
        onchange={(value) => ((volume = null), onchange({ volume: value }))}
      />
    </div>
    <div class="item">
      <span>{t("bulk.effect")}</span>
      {#if job.total}
        <div class="job" role="progressbar" aria-valuenow={job.done} aria-valuemax={job.total} aria-label={t("bulk.effect")} style:--done={job.done / job.total}>
          <span class="num">{t("bulk.working", { done: number(job.done), total: number(job.total) })}</span>
        </div>
      {:else}
        <Select value={effect ?? MIXED} options={effects} label={t("bulk.effect")} onchange={(value) => value !== MIXED && applyEffect(value)} />
      {/if}
      <p class="about">{t("bulk.effectAbout")}</p>
    </div>
    <div class="item">
      <span>{t("sound.mode")}</span>
      <Select value={mode === undefined ? MIXED : mode} options={modes} label={t("sound.mode")} onchange={(value) => value !== MIXED && onchange({ mode: value })} />
    </div>
    <div class="item">
      <span>{t("sound.target")}</span>
      <Select value={target === undefined ? MIXED : target} options={targets} label={t("sound.target")} onchange={(value) => value !== MIXED && onchange({ target: value })} />
    </div>
    <div class="item line">
      <span class="grow">{t("sound.solo")}{#if solo === undefined}{@render differ()}{/if}</span>
      <Toggle on={solo ?? false} label={t("sound.solo")} onchange={(on) => onchange({ solo: on })} />
    </div>
    <div class="item line">
      <span class="grow">{t("bulk.favorite")}{#if favorite === undefined}{@render differ()}{/if}</span>
      <Toggle on={favorite ?? false} label={t("bulk.favorite")} onchange={(on) => onchange({ favorite: on })} />
    </div>

    <div class="actions">
      <button disabled={copying} onclick={async () => ((copying = true), await onduplicate(), (copying = false))}><Icon name="copy" size={17} />{t("sound.duplicate")}</button>
      <button onclick={onexport}><Icon name="upload" size={17} />{t("action.export")}</button>
      {#if sounds.some((sound) => sound.hotkey)}
        <button onclick={() => onchange({ hotkey: null })}><Icon name="keyboard" size={17} />{t("bulk.removeHotkeys")}</button>
      {/if}
      {#if collection && inside.get(collection.id)}
        <button onclick={onremove}><Icon name="folderOut" size={17} /><span dir="auto">{t("collection.remove", { name: collection.name })}</span></button>
      {/if}
      <button class="delete" onclick={ondelete}><Icon name="trash" size={17} />{t("action.delete")}</button>
    </div>
  </div>
</aside>

<style>
  aside {
    flex: none;
    display: flex;
    flex-direction: column;
    width: clamp(264px, 28vw, 304px);
    margin-bottom: 12px;
    margin-inline-end: 12px;
    border-radius: 22px;
    background: var(--pane);
    overflow: hidden;
    animation: enter 0.28s var(--ease);
  }
  .cover {
    position: relative;
    flex: none;
    height: 96px;
    background: var(--raised);
    overflow: hidden;
  }
  .stack {
    position: absolute;
    inset: 20px 0 0;
    display: grid;
    justify-items: center;
  }
  .stack i {
    grid-area: 1 / 1;
    display: grid;
    place-items: center;
    width: 56px;
    height: 56px;
    border-radius: 16px;
    box-shadow:
      inset 0 1.5px 0 rgb(255 255 255 / 0.36),
      inset 0 -3px 0 rgb(0 0 0 / 0.11),
      0 0 0 3px var(--raised);
    font-size: 28px;
    font-style: normal;
    transform: translate(calc(var(--at) * 44px), calc(var(--at) * var(--at) * 3px)) rotate(calc(var(--at) * 7deg));
    transition: transform 0.24s var(--ease);
  }
  .close {
    position: absolute;
    z-index: 9;
    top: 10px;
    inset-inline-end: 10px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 10px;
    color: var(--dim);
  }
  .close:hover {
    background: var(--hover);
    color: var(--text);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 58px;
    padding: 12px 18px 10px;
  }
  .head h2 {
    font-size: 20px;
    font-weight: 720;
    letter-spacing: -0.02em;
    line-height: 1.15;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: 0 18px 14px;
  }
  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 7px;
    margin-top: 18px;
  }
  .first {
    margin-top: 6px;
  }
  .item > span,
  .line > span {
    font-weight: 600;
    font-size: 13px;
  }
  .item b {
    float: inline-end;
    color: var(--dim);
    font-weight: 560;
  }
  small {
    float: inline-end;
    color: var(--faint);
    font-size: 12.5px;
    font-weight: 560;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    max-width: 100%;
    height: 32px;
    background: var(--raised);
    font-size: 13px;
  }
  .chip:hover {
    background: var(--hover);
  }
  .chip[aria-pressed="true"] {
    background: var(--solid);
  }
  .chip[aria-pressed="mixed"] {
    color: var(--text);
    box-shadow: inset 0 0 0 1.5px var(--faint);
  }
  .part {
    color: var(--dim);
  }
  .new {
    background: none;
    color: var(--dim);
  }
  .emoji {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: 11px;
    background: var(--raised);
    font-size: 21px;
  }
  .emoji:hover {
    background: var(--hover);
  }
  .about {
    color: var(--faint);
    font-size: 12.5px;
  }
  .job {
    position: relative;
    display: grid;
    place-items: center;
    height: 38px;
    border-radius: 11px;
    background: var(--raised);
    overflow: hidden;
    font-weight: 600;
  }
  .job::before {
    content: "";
    position: absolute;
    inset: 0;
    background: color-mix(in srgb, var(--accent), transparent 55%);
    transform: scaleX(var(--done));
    transform-origin: left;
  }
  :global([dir="rtl"]) .job::before {
    transform-origin: right;
  }
  .job span {
    position: relative;
  }
  .actions {
    display: grid;
    margin: 20px -10px 0;
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }
  .actions button {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 5px 10px;
    border-radius: 10px;
    font-weight: 540;
  }
  .actions button :global(svg) {
    flex: none;
    color: var(--dim);
  }
  .actions button:hover {
    background: var(--raised);
  }
  .actions button:disabled {
    opacity: 0.42;
  }
  .actions .delete,
  .actions .delete :global(svg) {
    color: var(--bad);
  }
</style>
