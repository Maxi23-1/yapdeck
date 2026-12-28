<script lang="ts">
  // What is always at hand on a deck, whichever drawer is open: how loud it is, and how fast.
  import type { Side } from "./api";
  import { decks } from "./decks.svelte";
  import Speed from "./Speed.svelte";
  import Volume from "./Volume.svelte";

  let { side, row = false }: { side: Side; row?: boolean } = $props();
</script>

<div class={["sliders", { row }]}>
  <!-- With every control in sight, the mixer in the middle has the volumes. -->
  {#if !decks.full}<Volume {side} />{/if}
  <Speed {side} />
</div>

<style>
  .sliders {
    display: grid;
    gap: 5px;
  }
  .row {
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    gap: 10px;
  }
  /* Next to each other they need the room for themselves. */
  @container deck (max-width: 620px) {
    .row :global(output) {
      display: none;
    }
  }
  .sliders :global {
    .line {
      display: flex;
      align-items: center;
      gap: 7px;
      min-width: 0;
      height: 24px;
    }
    .line button {
      display: grid;
      place-items: center;
      flex: none;
      width: 26px;
      height: 24px;
      border-radius: 8px;
      color: var(--dim);
    }
    .line button:hover {
      background: var(--raised);
      color: var(--text);
    }
    .line button[aria-pressed="true"] {
      color: var(--bad);
    }
    .line button:disabled {
      pointer-events: none;
    }
    .line output {
      flex: none;
      min-width: 38px;
      font-size: 12.5px;
      font-weight: 640;
      color: var(--dim);
      text-align: end;
    }
    .line > span {
      position: relative;
      flex: 1;
      min-width: 0;
      height: 24px;
    }
    .line > span::before,
    .line b,
    .line i {
      content: "";
      position: absolute;
      inset: 8px 0;
      border-radius: 9px;
    }
    .line > span::before {
      background: var(--hover);
    }
    .line input {
      position: relative;
      width: 100%;
      height: 24px;
      margin: 0;
      background: none;
      -webkit-appearance: none;
      appearance: none;
    }
    .line input::-webkit-slider-thumb {
      -webkit-appearance: none;
      width: 12px;
      height: 22px;
      border-radius: 6px;
      background: var(--solid);
    }
  }
</style>
