<script lang="ts">
  import { onDestroy } from "svelte";
  import type { ClipEdit, Draft, Id, Sound } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, maybe, number, t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { app, attempt, replaceSound, soundColor, toast } from "../lib/state.svelte";
  import ChainEditor from "./ChainEditor.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import Hotkey from "./Hotkey.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Slider from "./Slider.svelte";
  import Toggle from "./Toggle.svelte";
  import Trimmer from "./Trimmer.svelte";

  let { sound, draft, onclose }: { sound?: Sound; draft?: Draft; onclose: () => void } = $props();

  // The dialog is rebuilt for every sound, so these are only ever read once.
  // svelte-ignore state_referenced_locally
  const id: Id = sound?.id ?? draft!.id;
  // svelte-ignore state_referenced_locally
  const from = sound?.edit;
  // svelte-ignore state_referenced_locally
  let title = $state(sound?.title ?? draft!.title);

  const blank = (): ClipEdit => ({ start: 0, end: null, fade_in: 0, fade_out: 0, speed: 1, pitch: 0, reverse: false, effects: [] });
  let edit = $state<ClipEdit>(from ? structuredClone(from) : blank());
  let preset = $state<string | null>(null);
  let wave = $state.raw<{ duration: number; bars: number[] } | null>(null);
  let emoji = $state<string | null>(null);
  let picking = $state(false);
  let hotkey = $state<string | null>(null);
  let collections = $state<Id[]>([]);
  let advanced = $state((from?.effects.length ?? 0) > 0);
  let busy = $state(false);

  // Enough detail to zoom into a song, without sending a megabyte for one.
  // svelte-ignore state_referenced_locally
  attempt(call("waveform", { id, count: Math.min(24000, Math.max(800, Math.round((sound?.duration ?? draft!.duration) * 120))) })).then(
    (found) => found && (wave = found),
  );

  const length = $derived(((edit.end ?? wave?.duration ?? 0) - edit.start) / edit.speed);
  const untouched = $derived(JSON.stringify(edit) === JSON.stringify(blank()));
  const color = $derived(sound ? soundColor(sound) : PALETTE[collections[0] ? app.collectionById.get(collections[0])!.color : 0]);

  const now = $derived(app.playing.findLast((item) => item.sound === id || !app.byId.has(item.sound)));
  const cursor = $derived(
    now && wave
      ? edit.reverse
        ? (edit.end ?? wave.duration) - now.position * edit.speed
        : edit.start + now.position * edit.speed
      : null,
  );

  /** One of the effects, but worth a switch of its own next to playing backwards. */
  const inverted = $derived(edit.effects.some((effect) => effect.kind === "invert" && effect.enabled !== false));
  function invert(on: boolean) {
    const others = edit.effects.filter((effect) => effect.kind !== "invert");
    edit.effects = on ? [...others, { kind: "invert", enabled: true, params: {} }] : others;
    listen(false);
  }

  const snapshot = () => $state.snapshot(edit) as ClipEdit;

  function choose(presetId: string | null) {
    const { start, end, fade_in, fade_out } = edit;
    const base = app.clipPresets.find((item) => item.id === presetId)?.edit ?? blank();
    preset = presetId;
    edit = { ...structuredClone(base), start, end, fade_in, fade_out };
    listen(false);
  }

  function listen(toOthers: boolean) {
    call("stop_all").catch(() => {});
    attempt(call("preview_edit", { id, edit: snapshot(), toOthers }));
  }

  async function save() {
    busy = true;
    const final = untouched ? null : snapshot();
    const saved = sound
      ? await attempt(call("apply_edit", { id, edit: final }))
      : await attempt(call("add_draft", { id, options: { title: title.trim() || draft!.title, collections, emoji, hotkey, edit: final } }));
    busy = false;
    if (!saved) return;
    if (sound) replaceSound(saved);
    else toast(t("sounds.added", { title: saved.title }));
    call("stop_all").catch(() => {});
    onclose();
  }

  function cancel() {
    call("stop_all").catch(() => {});
    if (draft) call("drop_draft", { id }).catch(() => {});
    onclose();
  }

  onDestroy(() => call("stop_all").catch(() => {}));
</script>

<Modal title={sound ? t("editor.title", { title: sound.title }) : t("editor.new")} width={900} onclose={cancel}>
  {#if draft}
    <div class="identity">
      <button class="emoji" style:background={color} aria-label={t("sound.emoji")} onclick={() => (picking = !picking)}>
        {#if emoji}{emoji}{:else}<Icon name="plus" />{/if}
      </button>
      <input class="field title" dir="auto" aria-label={t("sound.title")} bind:value={title} />
      <Hotkey value={hotkey} label={t("sound.hotkey")} onchange={(key) => (hotkey = key)} />
    </div>
    {#if picking}<div class="picker"><EmojiPicker value={emoji} onchange={(next) => ((emoji = next), (picking = false))} /></div>{/if}
    {#if app.collections.length}
      <div class="chips">
        {#each app.collections as item (item.id)}
          <button
            class="chip"
            aria-pressed={collections.includes(item.id)}
            onclick={() => (collections = collections.includes(item.id) ? collections.filter((c) => c !== item.id) : [...collections, item.id])}
          >
            {item.emoji ?? ""}
            {item.name}
          </button>
        {/each}
      </div>
    {/if}
  {/if}

  <Trimmer {wave} {color} {cursor} bind:start={edit.start} bind:end={edit.end} fadeIn={edit.fade_in * edit.speed} fadeOut={edit.fade_out * edit.speed} />

  <div class="transport">
    {#if now}
      <button class="btn main" onclick={() => call("stop_all")}><Icon name="stop" />{t("action.stop")}</button>
    {:else}
      <button class="btn main" onclick={() => listen(false)}><Icon name="play" />{t("editor.listen")}</button>
    {/if}
    <button class="btn" onclick={() => listen(true)}><Icon name="people" />{t("editor.tryOthers")}</button>
    <span class="grow"></span>
    <span class="dim num">{t("editor.length", { time: length >= 60 ? clock(length) : `${number(length, 1)} s` })}</span>
    <button class="btn bare" disabled={untouched} onclick={() => ((edit = blank()), (preset = null))}><Icon name="reset" />{t("action.reset")}</button>
  </div>

  <h2>{t("editor.effects")}</h2>
  <div class="chips presets">
    <button class="chip" aria-pressed={preset === null && edit.speed === 1 && edit.pitch === 0 && !edit.effects.length && !edit.reverse} onclick={() => choose(null)}>{t("editor.original")}</button>
    {#each app.clipPresets as item (item.id)}
      <button class="chip" aria-pressed={preset === item.id} title={item.about} onclick={() => choose(item.id)}>{maybe(`clip.${item.id}`, item.name)}</button>
    {/each}
  </div>

  <div class="knobs">
    <div>
      <span>{t("editor.speed")}<b class="num">{number(edit.speed, 2)}×</b></span>
      <Slider label={t("editor.speed")} value={edit.speed} min={0.25} max={4} step={0.01} log reset={1} oninput={(v) => (edit.speed = v)} />
    </div>
    <div>
      <span>{t("editor.pitch")}<b class="num">{edit.pitch > 0 ? "+" : ""}{number(edit.pitch, 1)}</b></span>
      <Slider label={t("editor.pitch")} value={edit.pitch} min={-24} max={24} step={0.5} reset={0} oninput={(v) => (edit.pitch = v)} />
    </div>
    <div>
      <span>{t("editor.fadeIn")}<b class="num">{number(edit.fade_in, 2)} s</b></span>
      <Slider label={t("editor.fadeIn")} value={edit.fade_in} max={5} step={0.05} reset={0} oninput={(v) => (edit.fade_in = v)} />
    </div>
    <div>
      <span>{t("editor.fadeOut")}<b class="num">{number(edit.fade_out, 2)} s</b></span>
      <Slider label={t("editor.fadeOut")} value={edit.fade_out} max={5} step={0.05} reset={0} oninput={(v) => (edit.fade_out = v)} />
    </div>
  </div>
  <div class="row switches">
    <Toggle on={edit.reverse} label={t("editor.reverse")} onchange={(on) => (edit.reverse = on)} /><span>{t("editor.reverse")}</span>
    <span class="gap"></span>
    <Toggle on={inverted} label={t("editor.invert")} onchange={invert} /><span title={t("editor.invertAbout")}>{t("editor.invert")}</span>
    <span class="grow"></span>
    <Toggle on={advanced} label={t("editor.advanced")} onchange={(on) => (advanced = on)} /><span>{t("editor.advanced")}</span>
  </div>
  {#if advanced}
    <div class="advanced">
      <ChainEditor
        chain={edit.effects}
        onchange={(chain) => (edit.effects = chain)}
        onparam={(effect, param, value) => (edit.effects[effect].params[param] = value)}
        ontoggle={(effect, on) => (edit.effects[effect].enabled = on)}
      />
    </div>
  {/if}

  {#snippet footer()}
    <button class="btn bare" onclick={cancel}>{t("action.cancel")}</button>
    <button class="btn main" disabled={busy || length < 0.05} onclick={save}>
      {busy ? t("editor.saving") : sound ? t("action.save") : t("editor.add")}
    </button>
  {/snippet}
</Modal>

<style>
  .identity {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 12px;
  }
  .emoji {
    display: grid;
    place-items: center;
    flex: none;
    width: 48px;
    height: 48px;
    border-radius: 15px;
    color: var(--ink);
    font-size: 27px;
  }
  .title {
    height: 48px;
    font-size: 18px;
    font-weight: 660;
  }
  .identity :global(.hotkey) {
    height: 48px;
    flex: none;
  }
  .picker {
    margin-bottom: 12px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 14px;
  }
  .chips .chip {
    background: var(--raised);
  }
  .chips .chip[aria-pressed="true"] {
    background: var(--solid);
  }
  .transport {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 24px;
  }
  h2 {
    margin-bottom: 12px;
  }
  .knobs {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 18px;
    margin-top: 6px;
  }
  .knobs span {
    display: flex;
    justify-content: space-between;
    font-size: 13px;
    color: var(--dim);
  }
  .knobs b {
    color: var(--text);
    font-weight: 600;
  }
  .switches {
    margin-top: 18px;
  }
  .gap {
    width: 14px;
  }
  .advanced {
    margin-top: 18px;
  }
</style>
