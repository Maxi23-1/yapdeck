<script lang="ts">
  // All songs at once: who gives the voice, the drums, the bass and the music right now.
  import Icon from "../components/Icon.svelte";
  import { number, t, type Key } from "../lib/i18n.svelte";
  import { PARTS, type Weave } from "./api";
  import { COLORS, act, decks } from "./decks.svelte";
  import { LETTERS } from "./rules";

  let { weave, slim = false }: { weave: Weave; slim?: boolean } = $props();
</script>

<section class={["weave", { slim }]} aria-label={t("dj.weave")}>
  <ul>
    {#each PARTS as part, at (part)}
      {const side = $derived(weave.parts[at])}
      <li style:--color={side === null ? "var(--raised)" : COLORS[side]} class={{ quiet: side === null }}>
        {#key side}<i></i>{/key}
        <span class="part clip">{t(`dj.stem.${part}` as Key)}</span>
        {#if side !== null}<b>{LETTERS[side]}</b>{#if !slim}<small class="clip" dir="auto">{decks.on[side]?.title ?? ""}</small>{/if}{/if}
      </li>
    {/each}
  </ul>
  <footer>
    <span class="grow clip num">{t("dj.weaveNext", { count: number(Math.max(1, Math.ceil(weave.left))) })}</span>
    <button class="btn small" onclick={() => act({ do: "weave", on: false })}><Icon name="stop" size={16} />{t("action.stop")}</button>
  </footer>
</section>

<style>
  .weave {
    display: flex;
    flex-direction: column;
    flex: 1;
    gap: 8px;
    min-width: 0;
    padding: 8px;
    border-radius: 24px;
    background: var(--pane);
  }
  ul {
    display: grid;
    grid-template-columns: 1fr 1fr;
    flex: 1;
    gap: 5px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-content: center;
    gap: 1px 6px;
    min-width: 0;
    min-height: 46px;
    padding: 5px 11px;
    border-radius: 16px;
    background: var(--raised);
    color: var(--ink);
    overflow: hidden;
  }
  .quiet {
    color: var(--dim);
  }
  /* The new colour runs in when somebody else takes over. */
  i {
    position: absolute;
    inset: 0;
    background: var(--color);
    animation: takeover 0.5s var(--ease);
  }
  @keyframes takeover {
    from {
      transform: translateX(-101%);
    }
  }
  span,
  b,
  small {
    position: relative;
  }
  .part {
    font-size: 15px;
    font-weight: 740;
    line-height: 19px;
  }
  b {
    font-size: 15px;
    font-weight: 780;
    line-height: 19px;
  }
  small {
    grid-column: 1 / -1;
    font-size: 12.5px;
    font-weight: 560;
    line-height: 16px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-inline-start: 8px;
    color: var(--dim);
    font-size: 13px;
    font-weight: 560;
  }
  .slim {
    flex: 1.9;
    flex-direction: row;
    padding: 5px;
    border-radius: 18px;
  }
  .slim ul {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 3px;
  }
  .slim li {
    min-height: 0;
    padding: 0 7px;
    border-radius: 9px;
  }
  .slim .part {
    grid-column: 1 / -1;
    font-size: 12.5px;
    line-height: 16px;
    text-align: center;
  }
  /* The colour has to be enough here, and the letter is still read out. */
  .slim b {
    position: absolute;
    clip-path: inset(50%);
  }
  .slim footer {
    padding: 0;
  }
  .slim footer span {
    display: none;
  }
  .slim footer .btn {
    width: 34px;
    height: 100%;
    padding: 0;
    border-radius: 13px;
    font-size: 0;
    gap: 0;
  }
</style>
