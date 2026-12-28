<script lang="ts">
  // What an app sounds like: a voice, a ready-made look or effects of one's own, with the quick controls on top.
  import { untrack } from "svelte";
  import type { ClipPreset, EffectConfig, MixerProgram, ProgramEffect, Quick, Voice } from "../lib/api";
  import { call } from "../lib/bridge";
  import { complete, filled, sameChain } from "../lib/effects";
  import { maybe, t } from "../lib/i18n.svelte";
  import { effectsOf, isNeutral, NEUTRAL } from "../lib/quick";
  import { app, attempt, toast } from "../lib/state.svelte";
  import { asCopy, blankVoice, nameOf } from "../lib/voices";
  import { looksFor } from "../dj/looks";
  import ChainEditor from "./ChainEditor.svelte";
  import Icon, { type IconName } from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import QuickStrip from "./QuickStrip.svelte";
  import VoiceGrid from "./VoiceGrid.svelte";

  let {
    id,
    name,
    program,
    onclose,
  }: {
    id: string;
    name: string;
    /** Undefined once the app has closed. */
    program: MixerProgram | undefined;
    onclose: () => void;
  } = $props();

  type Tab = "voices" | "looks" | "effects";
  const TABS: { id: Tab; icon: IconName; name: string }[] = [
    { id: "voices", icon: "mic", name: t("studio.voices") },
    { id: "looks", icon: "wand", name: t("chain.readyMade") },
    { id: "effects", icon: "sliders", name: t("mixer.effectAll") },
  ];

  const NOTHING: ProgramEffect = { voice: null, chain: [], quick: NEUTRAL };
  const whole = (chain: EffectConfig[]) => filled(chain, app.effectByKind);

  // What is reported arrives late, so what is set here counts while the sheet is open.
  let sound = $state.raw<ProgramEffect>(untrack(() => program?.effect) ?? NOTHING);
  let tab = $state<Tab>(untrack(() => (sound.chain.length && !sound.voice ? "effects" : "voices")));
  let query = $state("");
  let saving = $state(false);

  const chain = $derived(whole(sound.chain));
  const off = $derived(!chain.length && isNeutral(sound.quick));
  const looks = $derived(looksFor(app.clipPresets).map((look) => ({ ...look, name: maybe(`clip.${look.id}`, look.name), chain: whole(complete(look.edit.effects)), ...toneOf(look) })));
  const worn = $derived(looks.find((look) => sameChain(look.chain, chain) && alike(look.speed, sound.quick.speed) && alike(look.pitch, sound.quick.pitch)));
  const slowed = $derived(sound.quick.speed !== 1 || chain.some((item) => item.kind === "tempo" && item.enabled && item.params.speed !== 1));

  /** The speed and pitch of a look move the controls, where they can be seen and changed. */
  function toneOf({ edit }: ClipPreset): Pick<Quick, "speed" | "pitch"> {
    return { speed: Math.min(2, Math.max(0.5, edit.speed ?? 1)), pitch: Math.min(12, Math.max(-12, edit.pitch ?? 0)) };
  }
  const alike = (a: number, b: number) => Math.abs(a - b) < 1e-3;

  let resting: ReturnType<typeof setTimeout> | undefined;
  let waiting = false;

  /** At most 20 times a second, and always the last one. */
  function send() {
    if (resting) {
      waiting = true;
      return;
    }
    waiting = false;
    const work = call("set_program_effect", { id, effect: off ? null : sound });
    if (program) attempt(work);
    else work.catch(() => {});
    resting = setTimeout(() => {
      resting = undefined;
      if (waiting) send();
    }, 50);
  }

  function change(next: Partial<ProgramEffect>) {
    sound = { ...sound, ...next };
    send();
  }
  const setChain = (next: EffectConfig[]) => change({ chain: next, voice: next.length ? sound.voice : null });
  const patch = (at: number, more: Partial<EffectConfig>) => setChain(chain.with(at, { ...chain[at], ...more }));
  /** `null` takes it off again. */
  function dress(look: (typeof looks)[number] | null) {
    const { speed, pitch } = look ?? (worn ? NEUTRAL : sound.quick);
    change({ voice: null, chain: look?.chain ?? [], quick: { ...sound.quick, speed, pitch } });
  }
  const wear = (voice: Voice | null) => change({ voice: voice?.id ?? null, chain: whole(voice?.chain ?? []) });

  /** Back again after it was closed, it gets what was set in the meantime. */
  let here = untrack(() => !!program);
  $effect(() => {
    if (program && !here) untrack(send);
    here = !!program;
  });

  /** From now on the new voice does what the controls did. */
  async function keep() {
    saving = true;
    const base = app.voices.find((voice) => voice.id === sound.voice);
    const voice: Voice = base ? { ...base, ...asCopy(base) } : blankVoice(worn?.name);
    const saved = await attempt(call("save_voice", { voice: { ...voice, favorite: false, chain: [...chain, ...whole(effectsOf(sound.quick))] } }));
    saving = false;
    if (!saved) return;
    change({ voice: saved.id, chain: whole(saved.chain), quick: NEUTRAL });
    query = "";
    toast(t("lab.saved", { name: nameOf(saved) }));
  }

  let panel: HTMLElement;

  function go(next: Tab) {
    if (next === tab) return;
    panel.parentElement!.scrollTop = 0;
    tab = next;
  }

  function step(event: KeyboardEvent) {
    const forward = document.documentElement.dir === "rtl" ? "ArrowLeft" : "ArrowRight";
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const at = TABS.findIndex((item) => item.id === tab) + (event.key === forward ? 1 : -1);
    go(TABS[(at + TABS.length) % TABS.length].id);
    (event.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-tab="${tab}"]`)?.focus();
  }
</script>

<Modal title={t("mixer.effectFor", { name })} width={880} tall {onclose}>
  {#snippet top()}
    <QuickStrip quick={sound.quick} onchange={(quick) => change({ quick: { ...sound.quick, ...quick } })} />
    <p class="note" aria-live="polite">
      {#if !program}{t("mixer.appClosed", { name })}{:else if slowed}{t("mixer.slowNote")}{:else}{t("mixer.effectAbout")} {t("mixer.effectEnds")}{/if}
    </p>
    <div class="bar">
      <div class="tabs" role="tablist" tabindex="-1" aria-label={t("mixer.effect")} onkeydown={step}>
        {#each TABS as item (item.id)}
          <button role="tab" data-tab={item.id} aria-selected={tab === item.id} tabindex={tab === item.id ? 0 : -1} onclick={() => go(item.id)}><Icon name={item.icon} size={17} />{item.name}</button>
        {/each}
      </div>
      {#if tab === "voices"}
        <input class="field" placeholder={t("voices.search")} aria-label={t("voices.search")} spellcheck="false" bind:value={query} />
      {/if}
    </div>
  {/snippet}

  <div role="tabpanel" aria-label={TABS.find((item) => item.id === tab)!.name} bind:this={panel}>
    {#if tab === "voices"}
      <VoiceGrid value={sound.voice ?? (chain.length ? undefined : null)} level={program?.level ?? 0} {query} onchange={wear} />
    {:else if tab === "looks"}
      <div class="looks">
        <button aria-pressed={!chain.length && !worn} onclick={() => dress(null)}>{t("editor.original")}</button>
        {#each looks as look (look.id)}
          <button aria-pressed={look === worn} title={look.about} onclick={() => dress(look === worn ? null : look)}>{look.name}</button>
        {/each}
      </div>
    {:else}
      <ChainEditor
        inviting
        looks={false}
        {chain}
        onchange={(next) => setChain(whole(next))}
        onparam={(at, param, value) => patch(at, { params: { ...chain[at].params, [param]: value } })}
        ontoggle={(at, enabled) => patch(at, { enabled })}
      />
    {/if}
  </div>

  {#snippet footer()}
    <button class="btn bare" disabled={off} onclick={() => change(NOTHING)}><Icon name="reset" />{t("quick.reset")}</button>
    <span class="grow"></span>
    <button class="btn" disabled={off || saving} onclick={keep}><Icon name="plus" />{t("quick.keep")}</button>
    <button class="btn main" onclick={onclose}>{t("action.done")}</button>
  {/snippet}
</Modal>

<style>
  .note {
    margin: 10px 2px 12px;
    font-size: 13px;
    line-height: 1.35;
    color: var(--dim);
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .bar .field {
    flex: 0 1 230px;
    min-width: 0;
  }
  .tabs {
    display: flex;
    gap: 3px;
    padding: 3px;
    border-radius: 13px;
    background: var(--raised);
  }
  .tabs button {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 32px;
    padding: 0 13px;
    border-radius: 10px;
    color: var(--dim);
    font-weight: 620;
    white-space: nowrap;
    transition: background 0.12s, color 0.12s;
  }
  .tabs button:hover {
    color: var(--text);
  }
  .tabs button[aria-selected="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
  .looks {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .looks button {
    height: 42px;
    padding: 0 17px;
    border-radius: 14px;
    background: var(--raised);
    font-weight: 620;
    transition: background 0.12s, transform 0.14s var(--ease);
  }
  .looks button:hover {
    background: var(--hover);
  }
  .looks button:active {
    transform: scale(0.96);
  }
  .looks button[aria-pressed="true"] {
    background: var(--accent);
    color: var(--ink);
  }
</style>
