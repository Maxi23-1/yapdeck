<script lang="ts">
  // One source in the mixer: who it is, its faders, and the buttons under them.
  import type { Snippet } from "svelte";

  let {
    name,
    color,
    single = false,
    idle = false,
    tile,
    extra,
    children,
    foot,
  }: {
    name: string;
    color: string;
    /** Has one fader instead of two. */
    single?: boolean;
    idle?: boolean;
    tile: Snippet;
    extra?: Snippet;
    children: Snippet;
    foot: Snippet;
  } = $props();
</script>

<section class={["strip", { single, idle }]} aria-label={name} style:--color={color}>
  <div class="tile">{@render tile()}</div>
  <strong class="clip" title={name} dir="auto">{name}</strong>
  {#if extra}<div class="extra">{@render extra()}</div>{/if}
  <!-- Left is always what you hear, also in languages that run the other way. -->
  <div class="faders" dir="ltr">{@render children()}</div>
  <div class="foot" dir="ltr">{@render foot()}</div>
</section>

<style>
  .strip {
    display: flex;
    flex-direction: column;
    align-items: center;
    flex: 1 0 156px;
    max-width: 196px;
    min-width: 0;
    padding: 14px 12px 12px;
    border-radius: 24px;
    background: var(--pane);
  }
  .single {
    flex: 0.6 0 108px;
    max-width: 124px;
  }
  .tile {
    display: grid;
    place-items: center;
    flex: none;
    width: 42px;
    height: 42px;
    border-radius: 13px;
    background: var(--color);
    color: var(--ink);
    font-size: 20px;
    font-weight: 780;
    overflow: hidden;
  }
  .tile:has(:global(img)) {
    background: none;
    border-radius: 0;
  }
  .tile :global(img) {
    width: 38px;
    height: 38px;
    object-fit: contain;
  }
  strong {
    flex: none;
    max-width: 100%;
    margin-top: 7px;
    font-size: 13.5px;
    font-weight: 650;
  }
  .single strong {
    min-height: 1.45em;
    line-height: 1.25;
    text-align: center;
    white-space: normal;
  }
  .extra {
    flex: none;
    width: 100%;
    margin-top: 6px;
  }
  .extra:not(:has(:global(*))) {
    display: none;
  }
  .extra :global(button) {
    height: 28px;
    padding: 0 7px 0 10px;
    gap: 4px;
    border-radius: 9px;
    font-size: 12px;
    color: var(--dim);
  }
  .extra :global(button:hover) {
    color: var(--text);
  }
  .faders,
  .foot {
    display: flex;
    justify-content: center;
    gap: 10px;
    width: 100%;
  }
  .faders {
    flex: 1;
    min-height: 0;
    margin-top: 10px;
  }
  .foot {
    flex: none;
    height: 34px;
    margin-top: 8px;
  }
  .foot > :global(*) {
    flex: 1;
    max-width: 72px;
  }
  .foot > :global(.both) {
    max-width: 154px;
  }
  .foot :global(button) {
    display: grid;
    place-items: center;
    border-radius: 11px;
    background: var(--raised);
    color: var(--dim);
    transition: background 0.12s, color 0.12s;
  }
  .foot :global(button:hover) {
    background: var(--hover);
    color: var(--text);
  }
  .foot :global(button[aria-pressed="true"]) {
    background: #ff7d68;
    color: var(--ink);
  }
  .foot :global(button.lit) {
    background: var(--good);
    color: var(--ink);
  }
  .idle .tile,
  .idle strong,
  .idle .faders {
    opacity: 0.5;
    transition: opacity 0.16s;
  }
  .idle:hover .tile,
  .idle:hover strong,
  .idle:hover .faders,
  .idle:focus-within :is(.tile, strong, .faders) {
    opacity: 1;
  }
  @media (max-height: 660px) {
    .strip {
      padding: 10px 12px;
    }
    .tile {
      width: 34px;
      height: 34px;
      border-radius: 11px;
      font-size: 17px;
    }
    .tile :global(img) {
      width: 32px;
      height: 32px;
    }
    strong {
      margin-top: 4px;
    }
    .extra {
      margin-top: 4px;
    }
    .faders {
      margin-top: 6px;
    }
    .foot {
      height: 30px;
      margin-top: 6px;
    }
  }
</style>
