<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { ClipEdit, Draft, Id, Sound } from "../lib/api";
  import { call } from "../lib/bridge";
  import { clock, maybe, number, t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import type { DjSong } from "../dj/api";
  import { app, attempt, replaceSound, soundColor, stopSound, toast } from "../lib/state.svelte";
  import ChainEditor from "./ChainEditor.svelte";
  import EmojiPicker from "./EmojiPicker.svelte";
  import Hotkey from "./Hotkey.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import Slider from "./Slider.svelte";
  import Toggle from "./Toggle.svelte";
  import Trimmer from "./Trimmer.svelte";

  let {
    sound,
    draft,
    song,
    onclose,
    onsaved,
  }: {
    sound?: Sound;
    draft?: Draft;
    /** One for the decks, which others only hear on them. */
    song?: DjSong;
    onclose: () => void;
    onsaved?: (song: DjSong) => void;
  } = $props();

  /** What playback calls it while an edit is tried. */
  const TRIED = "try-edit";
  const LOOPED = "editor.looped";
  let closed = false;

  // The dialog is rebuilt for every sound, so these are only ever read once.
  // svelte-ignore state_referenced_locally
  const subject = (sound ?? draft ?? song)!;
  const id: Id = subject.id;
  // svelte-ignore state_referenced_locally
  const from = sound?.edit ?? song?.edit;
  // svelte-ignore state_referenced_locally
  let title = $state(subject.title);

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

  /** Around and around while the edit is made, so that every change can be heard. */
  let looped = $state(localStorage.getItem(LOOPED) !== "no");
  /** It is being decoded, and plays right after. */
  let starting = $state(false);

  // Enough detail to zoom into a song, without sending a megabyte for one.
  // svelte-ignore state_referenced_locally
  attempt(call(song ? "dj_song_wave" : "waveform", { id, count: Math.min(24000, Math.max(800, Math.round(subject.duration * 120))) })).then(
    (found) => {
      if (!found) return;
      wave = found;
      // By the time somebody wants to hear it, it is there.
      if (!closed) call("try_open", { id, song: !!song }).catch(() => {});
    },
  );

  const length = $derived(((edit.end ?? wave?.duration ?? 0) - edit.start) / edit.speed);
  const untouched = $derived(JSON.stringify(edit) === JSON.stringify(blank()));
  const color = $derived(sound ? soundColor(sound) : PALETTE[collections[0] ? app.collectionById.get(collections[0])!.color : 0]);

  const now = $derived(app.playing.findLast((item) => item.sound === TRIED));
  const playing = $derived(!!now);
  // Until the first report comes in, the position is zero wherever it begins.
  const cursor = $derived(now && wave ? now.position || (edit.reverse ? (edit.end ?? wave.duration) : edit.start) : null);

  /** One of the effects, but worth a switch of its own next to playing backwards. */
  const inverted = $derived(edit.effects.some((effect) => effect.kind === "invert" && effect.enabled !== false));
  function invert(on: boolean) {
    const others = edit.effects.filter((effect) => effect.kind !== "invert");
    edit.effects = on ? [...others, { kind: "invert", enabled: true, params: {} }] : others;
    hear();
  }

  const snapshot = () => $state.snapshot(edit) as ClipEdit;

  function choose(presetId: string | null) {
    const { start, end, fade_in, fade_out } = edit;
    const base = app.clipPresets.find((item) => item.id === presetId)?.edit ?? blank();
    preset = presetId;
    edit = { ...structuredClone(base), start, end, fade_in, fade_out };
    hear();
  }

  /** What plays already changes by itself. */
  function hear() {
    if (!playing && !starting) listen(false);
  }

  async function listen(toOthers: boolean) {
    if (starting) return;
    starting = true;
    stopSound(id);
    // Others hear it once, the way it will be.
    const version = { edit: snapshot(), looped: looped && !toOthers };
    once = toOthers;
    sent = JSON.stringify(version);
    await attempt(call("try_play", { id, song: !!song, ...version, toOthers }));
    starting = false;
    if (closed) silence();
  }

  // Every change is heard while it plays. One is sent after the other, and always the latest.
  let sent = "";
  let sending = false;
  let once = false;
  async function follow() {
    if (sending) return;
    sending = true;
    while (playing && !closed) {
      const version = { edit: snapshot(), looped: looped && !once };
      const next = JSON.stringify(version);
      if (next === sent) break;
      sent = next;
      await call("try_change", { id, ...version }).catch(() => {});
      await new Promise((resolve) => setTimeout(resolve, 24));
    }
    sending = false;
  }
  $effect(() => {
    void [JSON.stringify(edit), looped];
    if (playing) untrack(follow);
  });

  function repeat() {
    looped = !looped;
    once = false;
    localStorage.setItem(LOOPED, looped ? "yes" : "no");
  }

  const silence = () => stopSound(TRIED);

  async function save() {
    busy = true;
    const final = untouched ? null : snapshot();
    if (song) {
      const saved = await attempt(call("dj_edit_song", { id, edit: final }));
      busy = false;
      if (!saved) return;
      onsaved?.(saved);
      return onclose();
    }
    const saved = sound
      ? await attempt(call("apply_edit", { id, edit: final }))
      : await attempt(call("add_draft", { id, options: { title: title.trim() || draft!.title, collections, emoji, hotkey, edit: final } }));
    busy = false;
    if (!saved) return;
    if (sound) replaceSound(saved);
    else toast(t("sounds.added", { title: saved.title }));
    silence();
    onclose();
  }

  function cancel() {
    silence();
    if (draft) call("drop_draft", { id }).catch(() => {});
    onclose();
  }

  onDestroy(() => {
    closed = true;
    call("try_close", { id }).catch(() => {});
  });
</script>

<Modal title={draft ? t("editor.new") : t("editor.title", { title: subject.title })} width={900} onclose={cancel}>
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
      <button class="btn main" onclick={silence}><Icon name="stop" />{t("action.stop")}</button>
    {:else}
      <button class="btn main" aria-busy={starting} onclick={() => listen(false)}><Icon name="play" />{t("editor.listen")}</button>
    {/if}
    <button class="btn icon loop" aria-pressed={looped} aria-label={t("studio.loop")} title={t("studio.loop")} onclick={repeat}><Icon name="loop" /></button>
    {#if !song}<button class="btn" onclick={() => listen(true)}><Icon name="people" />{t("editor.tryOthers")}</button>{/if}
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
    <Toggle on={edit.reverse} label={t("editor.reverse")} onchange={(on) => ((edit.reverse = on), hear())} /><span>{t("editor.reverse")}</span>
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
      {busy ? t("editor.saving") : draft ? t("editor.add") : t("action.save")}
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
  .loop {
    color: var(--dim);
  }
  .loop[aria-pressed="true"] {
    background: var(--hover);
    color: var(--text);
  }
  .btn[aria-busy="true"] {
    animation: wait 0.9s ease-in-out infinite alternate;
  }
  @keyframes wait {
    to {
      opacity: 0.55;
    }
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
