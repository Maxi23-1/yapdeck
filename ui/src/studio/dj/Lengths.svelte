<script lang="ts">
  // How many beats something takes.
  import { number, t } from "../../lib/i18n.svelte";

  let { choices, value, onpick }: { choices: number[]; value: number; onpick: (beats: number) => void } = $props();
</script>

<div class="line">
  <span>{t("studio.dj.beats")}</span>
  <div role="group" aria-label={t("studio.dj.beats")}>
    {#each choices as beats (beats)}<button class="num" aria-pressed={value === beats} onclick={() => value !== beats && onpick(beats)}>{number(beats)}</button>{/each}
  </div>
</div>

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 14px;
    font-weight: 600;
  }
  .line > span {
    flex: 1;
  }
  div div {
    display: flex;
    gap: 3px;
    padding: 3px;
    border-radius: 12px;
    background: var(--raised);
  }
  button {
    min-width: 36px;
    height: 30px;
    border-radius: 9px;
    color: var(--dim);
    font-size: 13.5px;
    font-weight: 640;
    text-align: center;
  }
  button:hover {
    color: var(--text);
  }
  button[aria-pressed="true"] {
    background: var(--solid);
    color: var(--on-solid);
  }
</style>
