<script lang="ts">
  // What is chosen, a whole track or everything: volume, speed, ready-made effects and repairs.
  import type { EffectConfig, Voice } from "../lib/api";
  import { joined, PLAIN, type Copied, type Sounding } from "../lib/copied.svelte";
  import { chainOf, complete } from "../lib/effects";
  import { maybe, number, t, tn } from "../lib/i18n.svelte";
  import { app } from "../lib/state.svelte";
  import ChainEditor from "../components/ChainEditor.svelte";
  import CopyEffects from "../components/CopyEffects.svelte";
  import EffectSheet from "../components/EffectSheet.svelte";
  import Icon, { type IconName } from "../components/Icon.svelte";
  import Slider from "../components/Slider.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { dj } from "./dj/dj.svelte";
  import { label } from "./draw";
  import * as edit from "./edit";
  import { SHORTEST, pulse } from "./beats.svelte";
  import { studio, type Scope } from "./studio.svelte";
  import { fitting, noteName } from "./tempo";

  const SHORT = 11;
  let everything = $state(false);
  let picking = $state(false);
  let strength = $state(0.8);

  const chosen = $derived(studio.chosen);
  const clip = $derived(chosen[0] ?? null);
  const scope = $derived<Scope>(studio.scope === "track" && !studio.current ? "all" : studio.scope);
  const effects = $derived(scope === "clips" ? (clip?.effects ?? []) : scope === "track" ? studio.current!.effects : (studio.project?.effects ?? []));
  const same = (chain: EffectConfig[]) => JSON.stringify(chain) === JSON.stringify(effects);

  const presets = $derived(
    app.clipPresets
      .filter((preset) => scope === "clips" || (!preset.edit.reverse && chainOf(preset.edit).length))
      .map((preset) => {
        const shape = { speed: preset.edit.speed ?? 1, pitch: preset.edit.pitch ?? 0, reverse: preset.edit.reverse ?? false };
        const on = scope === "clips"
          ? !!clip && same(complete(preset.edit.effects)) && clip.speed === shape.speed && clip.pitch === shape.pitch && clip.reverse === shape.reverse
          : same(chainOf(preset.edit));
        return { ...preset, shape, on };
      }),
  );
  const plain = $derived(!effects.length && (scope !== "clips" || (!!clip && clip.speed === 1 && !clip.pitch && !clip.reverse)));
  const voice = $derived(effects.length ? (app.voices.find((voice) => voice.chain.length && same(complete(voice.chain))) ?? null) : null);
  const voiceName = (voice: Voice) => (voice.custom ? voice.name : maybe(`voice.${voice.id}`, voice.name));

  function setEffects(next: EffectConfig[], done = true) {
    if (scope === "clips") studio.reshape({ effects: next }, done);
    else if (scope === "track") studio.patchTrack(studio.current!.id, { effects: next }, done);
    else studio.patchProject({ effects: next }, done);
  }

  function use(preset: (typeof presets)[number] | null) {
    if (scope !== "clips") return setEffects(preset ? chainOf(preset.edit) : []);
    studio.reshape(preset ? { ...preset.shape, effects: complete(preset.edit.effects) } : { speed: 1, pitch: 0, reverse: false, effects: [] });
  }

  const sounding = $derived<Sounding>(scope === "clips" && clip ? { speed: clip.speed, pitch: clip.pitch, reverse: clip.reverse, effects } : { ...PLAIN, effects });
  function paste(held: Copied) {
    if (scope === "clips") studio.pasteEffects(held);
    else setEffects(joined(effects, chainOf(held), held.single));
  }

  const percent = (value: number) => `${number(value * 100)}%`;
  const tone = (value: number) => t("studio.semitones", { value: `${value > 0 ? "+" : ""}${number(value, 1)}` });
  const seconds = (value: number) => t("studio.seconds", { value: number(value, 2) });
  /** The pulse of what is chosen, once somebody looks here. */
  $effect(() => {
    if (scope === "clips" && clip && (studio.media.get(clip.media)?.duration ?? 0) >= SHORTEST) pulse.find(clip.media);
  });
  const beats = $derived(clip ? pulse.of(clip.media) : null);
  const bpm = $derived(beats && clip ? beats.bpm * clip.speed : 0);
  const fits = $derived(!!studio.tempo && Math.abs(fitting(bpm || 1, studio.tempo.bpm) - 1) < 0.002);

  const longest = $derived(clip ? Math.max(0.05, clip.length) : 1);

  const SCOPES = $derived<{ id: Scope; name: string }[]>([
    { id: "clips", name: studio.range ? t("studio.scopeRange") : t("studio.scopeClip") },
    ...(studio.current ? [{ id: "track" as const, name: t("studio.scopeTrack") }] : []),
    { id: "all", name: t("studio.scopeAll") },
  ]);
</script>

{#snippet slider(name: string, shown: string, value: number, options: { min?: number; max: number; step?: number; boost?: boolean; log?: boolean; reset: number }, change: (value: number) => void)}
  <div class="set">
    <span>{name}<b class="num">{shown}</b></span>
    <Slider label={name} text={shown} {value} {...options} oninput={change} onchange={() => studio.settle()} />
  </div>
{/snippet}

{#snippet repair(icon: IconName, name: string, about: string, run: () => void)}
  <button class="repair" disabled={!!studio.busy} onclick={run}>
    <Icon name={icon} size={19} />
    <span><strong>{name}</strong><small>{about}</small></span>
  </button>
{/snippet}

<div class="adjust">
  <div class="scopes" role="tablist" aria-label={t("studio.scope")}>
    {#each SCOPES as item (item.id)}<button role="tab" aria-selected={scope === item.id} onclick={() => (studio.scope = item.id)}>{item.name}</button>{/each}
  </div>

  {#if scope === "clips" && !clip}
    <div class="nothing">
      <Icon name="wave" size={34} />
      <p>{t("studio.chooseFirst")}</p>
    </div>
  {:else}
    <div class="scroll">
      {#if scope === "clips" && clip}
        <h3 class="clip" dir="auto">
          {chosen.length > 1 ? tn("studio.pieces", chosen.length) : clip.name || studio.media.get(clip.media)?.name}
          <span class="dim num">{label(studio.range ? studio.range.to - studio.range.from : clip.length, 0.1)}</span>
        </h3>
        <section>
          {@render slider(t("studio.volume"), percent(clip.gain), clip.gain, { max: 5, boost: true, reset: 1 }, (gain) => studio.change((old) => ({ ...old, gain }), false))}
          {@render slider(t("editor.speed"), `${number(clip.speed, 2)}×`, clip.speed, { min: 0.25, max: 4, step: 0.01, log: true, reset: 1 }, (speed) => studio.reshape({ speed }, false))}
          {@render slider(t("editor.pitch"), tone(clip.pitch), clip.pitch, { min: -24, max: 24, step: 0.5, reset: 0 }, (pitch) => studio.reshape({ pitch }, false))}
          {#if beats}
            <div class="pulse">
              <Icon name="metronome" size={18} />
              <span class="grow"><b class="num">{number(bpm, 1)} {t("studio.bpm")}</b>{#if beats.key}<small>{t(beats.key.minor ? "studio.minor" : "studio.major", { note: noteName(beats.key.tonic, clip.pitch, document.documentElement.lang) })}</small>{/if}</span>
              {#if fits}<span class="fits"><Icon name="check" size={16} />{t("studio.fits")}</span>
              {:else}<button disabled={!!studio.busy} title={t("studio.matchTempoAbout")} onclick={() => studio.matchTempo()}>{studio.tempo ? t("studio.matchTempo", { bpm: number(studio.tempo.bpm, 1) }) : t("studio.useTempo")}</button>{/if}
            </div>
          {/if}
          {#if clip.speed !== 1}
            {const tape = $derived(Math.round(12 * Math.log2(clip.speed) * 100) / 100)}
            <label class="switch"><span class="grow">{t("studio.likeTape")}</span><Toggle on={Math.abs(clip.pitch - tape) < 0.02} label={t("studio.likeTape")} onchange={(on) => studio.reshape({ pitch: on ? tape : 0 })} /></label>
          {/if}
          <div class="pair">
            {@render slider(t("editor.fadeIn"), seconds(clip.fadeIn), Math.min(clip.fadeIn, longest), { max: longest, step: 0.01, reset: 0 }, (fadeIn) => studio.change((old) => ({ ...old, fadeIn: edit.whole(Math.min(fadeIn, old.length - old.fadeOut)) }), false))}
            {@render slider(t("editor.fadeOut"), seconds(clip.fadeOut), Math.min(clip.fadeOut, longest), { max: longest, step: 0.01, reset: 0 }, (fadeOut) => studio.change((old) => ({ ...old, fadeOut: edit.whole(Math.min(fadeOut, old.length - old.fadeIn)) }), false))}
          </div>
          <div class="switch"><span class="grow">{t("editor.reverse")}</span><Toggle on={clip.reverse} label={t("editor.reverse")} onchange={(reverse) => studio.reshape({ reverse })} /></div>
        </section>
      {:else if scope === "track" && studio.current}
        {const track = $derived(studio.current)}
        <h3 class="clip" dir="auto">{track.name || t("studio.track", { number: studio.tracks.indexOf(track) + 1 })}</h3>
        <section>
          {@render slider(t("studio.volume"), percent(track.volume), track.volume, { max: 4, boost: true, reset: 1 }, (volume) => studio.patchTrack(track.id, { volume }, false))}
          {@render slider(t("studio.pan"), track.pan === 0 ? t("studio.middle") : t(track.pan < 0 ? "studio.left" : "studio.right", { value: percent(Math.abs(track.pan)) }), track.pan, { min: -1, max: 1, step: 0.05, reset: 0 }, (pan) => studio.patchTrack(track.id, { pan }, false))}
        </section>
      {:else if studio.project}
        <h3>{t("studio.scopeAll")}</h3>
        <section>
          {@render slider(t("studio.volume"), percent(studio.project.volume), studio.project.volume, { max: 4, boost: true, reset: 1 }, (volume) => studio.patchProject({ volume }, false))}
        </section>
      {/if}

      <h4>{t("studio.readyMade")}</h4>
      <div class="ready"><CopyEffects wide sound={sounding} onpaste={paste} /></div>
      <div class="chips">
        <button class={["voices", { on: voice }]} style:--color={voice?.color} onclick={() => (picking = true)}><Icon name="mic" size={16} />{voice ? voiceName(voice) : t("studio.voices")}</button>
        <button aria-pressed={plain} onclick={() => use(null)}>{t("editor.original")}</button>
        {#each presets as preset, at (preset.id)}
          {#if everything || at < SHORT || preset.on}
            <button aria-pressed={preset.on} title={preset.about} onclick={() => use(preset)}>{maybe(`clip.${preset.id}`, preset.name)}</button>
          {/if}
        {/each}
        <button class="more" onclick={() => (everything = !everything)}>{everything ? t("studio.less") : t("studio.more", { count: presets.length - SHORT })}</button>
      </div>

      {#if scope === "clips"}
        <h4>{t("studio.repairs")}</h4>
        {@render slider(t("studio.strength"), percent(strength), strength, { max: 1, step: 0.05, reset: 0.8 }, (value) => (strength = value))}
        <div class="repairs">
          {@render repair("mic", t("studio.voiceOnly"), t("studio.voiceOnlyAbout"), () => studio.keepVoice(strength))}
          {@render repair("headphones", t("studio.karaoke"), t("studio.karaokeAbout"), () => dj.karaoke())}
          {@render repair("noise", t("studio.hiss"), t("studio.hissAbout"), () => studio.run({ type: "noise", strength, sample: null }, "studio.removingNoise"))}
          {#if studio.range}{@render repair("ear", t("studio.learnNoise"), t("studio.learnNoiseAbout"), () => studio.learnNoise(strength))}{/if}
          {@render repair("scissors", t("studio.cutSilences"), t("studio.cutSilencesAbout"), () => studio.cutSilences())}
          {@render repair("sliders", t("studio.evenOut"), t("studio.evenOutAbout"), () => studio.evenOut())}
        </div>
      {/if}

      <h4>{t("studio.ownEffects")}</h4>
      <div class="own">
        <ChainEditor
          whole
          chain={effects}
          onchange={(chain) => setEffects(chain)}
          onparam={(at, param, value, done) => setEffects(effects.with(at, { ...effects[at], params: { ...effects[at].params, [param]: value } }), done)}
          ontoggle={(at, on) => setEffects(effects.with(at, { ...effects[at], enabled: on }))}
        />
      </div>
    </div>
  {/if}
</div>

{#if picking}
  <EffectSheet
    title={t("studio.voicesTitle")}
    about={t("studio.voicesAbout")}
    value={voice?.id ?? null}
    level={studio.playing && !studio.playing.paused ? app.levels.monitor : 0}
    onchange={(id) => setEffects(id ? complete(app.voices.find((voice) => voice.id === id)?.chain ?? []) : [])}
    onclose={() => (picking = false)}
  />
{/if}

<style>
  .adjust {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .scopes {
    display: flex;
    gap: 3px;
    margin: 0 12px 10px;
    padding: 3px;
    border-radius: 12px;
    background: var(--raised);
  }
  .scopes button {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 600;
    text-align: center;
    color: var(--dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .scopes button[aria-selected="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
  .nothing {
    flex: 1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 14px;
    padding: 0 34px 60px;
    text-align: center;
    color: var(--dim);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 2px 16px 20px;
  }
  h3 {
    margin-bottom: 8px;
    font-size: 16px;
    font-weight: 680;
  }
  h3 span {
    margin-inline-start: 6px;
    font-size: 13px;
    font-weight: 500;
  }
  h4 {
    margin: 20px 0 9px;
    font-size: 14px;
    font-weight: 680;
  }
  .ready {
    margin-bottom: 9px;
  }
  section {
    display: grid;
    gap: 9px;
  }
  .set > span {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    font-size: 13px;
    color: var(--dim);
  }
  b {
    font-weight: 600;
    color: var(--text);
    white-space: nowrap;
  }
  /* The button takes a row of its own where a language needs more room. */
  .pulse {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    min-height: 46px;
    padding: 6px;
    border-radius: 13px;
    background: var(--raised);
  }
  .pulse > :global(svg) {
    margin-inline-start: 6px;
  }
  .pulse .grow {
    flex: 1000 0 0;
    min-width: max-content;
  }
  .pulse small {
    display: block;
    font-size: 12px;
    color: var(--dim);
  }
  .pulse button {
    flex: 1 0 auto;
    justify-content: center;
    text-align: center;
    height: 34px;
    padding: 0 12px;
    border-radius: 10px;
    background: var(--accent);
    color: var(--ink);
    font-size: 13px;
    font-weight: 640;
  }
  .pulse button:disabled {
    opacity: 0.45;
  }
  .fits {
    display: flex;
    align-items: center;
    gap: 5px;
    padding-inline-end: 8px;
    font-size: 13px;
    color: var(--good);
  }
  .pair {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
  }
  .switch {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: var(--dim);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chips button {
    height: 31px;
    padding: 0 11px;
    border-radius: 10px;
    background: var(--raised);
    font-size: 13px;
    font-weight: 570;
  }
  .chips button:hover {
    background: var(--hover);
  }
  .chips button[aria-pressed="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
  .chips .voices {
    display: flex;
    align-items: center;
    gap: 6px;
    background: var(--accent);
    color: var(--ink);
    font-weight: 650;
  }
  .chips .voices:hover {
    background: color-mix(in srgb, var(--accent) 86%, white);
  }
  .chips .voices.on {
    background: var(--color);
    box-shadow: 0 0 0 2px var(--pane), 0 0 0 4px var(--text);
  }
  .chips .more {
    background: none;
    color: var(--dim);
  }
  .repairs {
    display: grid;
    gap: 4px;
    margin-top: 8px;
  }
  .repair {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-radius: 13px;
    background: var(--raised);
    transition: background 0.12s;
  }
  .repair:hover {
    background: var(--hover);
  }
  .repair:disabled {
    opacity: 0.45;
  }
  .repair strong {
    display: block;
    font-size: 13.5px;
    font-weight: 620;
  }
  .repair small {
    display: block;
    font-size: 12px;
    line-height: 1.3;
    color: var(--dim);
  }
  .own {
    --card: var(--raised);
  }
</style>
