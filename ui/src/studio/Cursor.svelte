<script lang="ts">
  // The line that shows where playing is. It has a component to itself because it moves in every
  // frame, and nothing else on the page should have to be looked at for that.
  import { RULER } from "./draw";
  import { studio } from "./studio.svelte";

  let { at }: { at: number } = $props();

  const { view } = studio;
  const x = $derived(Math.min(view.width + 20, Math.max(-20, (at - view.from) * view.scale)));
</script>

<svg width="12" height={view.height} style:transform="translateX({x - 6}px)" aria-hidden="true">
  <path d="M0 {RULER - 16}h12v7l-6 6-6-6z" /><rect x="5.25" y={RULER - 8} width="1.5" height={view.height} />
</svg>

<style>
  svg {
    position: absolute;
    top: 0;
    left: 0;
    fill: var(--text);
    pointer-events: none;
    will-change: transform;
  }
</style>
