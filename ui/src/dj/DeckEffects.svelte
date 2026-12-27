<script lang="ts">
  // Every look and every effect there is, on a deck that is playing.
  import ChainEditor from "../components/ChainEditor.svelte";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";
  import type { ClipPreset, EffectConfig } from "../lib/api";
  import { call } from "../lib/bridge";
  import { complete } from "../lib/effects";
  import { maybe, t } from "../lib/i18n.svelte";
  import { app, attempt } from "../lib/state.svelte";
  import type { Side } from "./api";
  import { COLORS, act, decks, setChain } from "./decks.svelte";
  import { looksFor } from "./looks";
  import { LETTERS } from "./rules";

  let { side, onclose }: { side: Side; onclose: () => void } = $props();

  const deck = $derived(decks.state.decks[side]);
  const looks = $derived(looksFor(app.clipPresets));
  const worn = $derived(looks.find((look) => look.id === deck.look));
  /** A look is where many begin, so its effects can be changed as well. */
  const chain = $derived(deck.chain ? decks.chains[side] : worn ? complete(worn.edit.effects) : []);

  /** From the look to effects of one's own, without a change that can be heard. */
  function change(next: EffectConfig[]) {
    if (worn) unwrap(worn);
    setChain(side, next);
  }
  function unwrap({ edit }: ClipPreset) {
    if (edit.speed && edit.speed !== 1) act({ do: "tempo", deck: side, value: edit.speed });
    if (edit.pitch) act({ do: "pitch", deck: side, semitones: Math.max(-12, Math.min(12, edit.pitch)) });
  }
  const with_ = (at: number, patch: (effect: EffectConfig) => EffectConfig) => change(chain.map((effect, index) => (index === at ? patch(effect) : effect)));

  function wear(look: string | null) {
    if (deck.chain) setChain(side, []);
    attempt(call("dj_look", { deck: side, look }));
  }
</script>

<Modal title={t("dj.effectsOn", { title: decks.on[side]?.title ?? LETTERS[side] })} width={880} {onclose}>
  <div class="page" style:--color={COLORS[side]}>
    <div class="chips">
      <button class="chip" aria-pressed={!deck.look && !deck.chain} onclick={() => wear(null)}>{t("editor.original")}</button>
      {#each looks as { id, name, about } (id)}
        <button class="chip" aria-pressed={deck.look === id} title={about} onclick={() => wear(deck.look === id ? null : id)}>{maybe(`clip.${id}`, name)}</button>
      {/each}
    </div>
    <h2>{t("dj.ownEffects")}</h2>
    <ChainEditor
      {chain}
      onchange={change}
      onparam={(at, param, value) => with_(at, (effect) => ({ ...effect, params: { ...effect.params, [param]: value } }))}
      ontoggle={(at, enabled) => with_(at, (effect) => ({ ...effect, enabled }))}
    />
  </div>
  {#snippet footer()}
    <button class="btn" disabled={!deck.track} onclick={() => act({ do: "toggle", deck: side })}><Icon name={deck.playing ? "pause" : "play"} />{deck.playing ? t("action.pause") : t("dj.play")}</button>
    <span class="grow"></span>
    <button class="btn bare" disabled={!deck.look && !deck.chain} onclick={() => wear(null)}><Icon name="reset" />{t("action.reset")}</button>
    <button class="btn main" onclick={onclose}>{t("action.done")}</button>
  {/snippet}
</Modal>

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 22px;
  }
  .chip {
    background: var(--raised);
  }
  .chip:hover {
    background: var(--hover);
  }
  .chip[aria-pressed="true"] {
    background: var(--color);
    color: var(--ink);
  }
  h2 {
    margin-bottom: 12px;
  }
</style>
