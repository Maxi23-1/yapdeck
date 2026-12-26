<script lang="ts">
  // The outline of a sound. One path, so a page full of them stays cheap to draw.
  let {
    bars,
    count = 40,
    played = null,
  }: { bars: number[]; count?: number; /** 0 to 1 */ played?: number | null } = $props();

  const path = $derived.by(() => {
    if (!bars.length) return "";
    let d = "";
    for (let n = 0; n < count; n++) {
      const from = Math.floor((n * bars.length) / count);
      const to = Math.max(from + 1, Math.floor(((n + 1) * bars.length) / count));
      let peak = 0;
      for (let at = from; at < to; at++) peak = Math.max(peak, bars[at]);
      const height = Math.max(1.4, (peak / 255) * 30);
      d += `M${n * 4 + 2} ${(16 - height / 2).toFixed(1)}v${height.toFixed(1)}`;
    }
    return d;
  });
</script>

<svg viewBox="0 0 {count * 4} 32" preserveAspectRatio="none" aria-hidden="true">
  <path d={path} opacity={played === null ? 1 : 0.28} />
  {#if played !== null}
    <path d={path} style:clip-path="inset(0 {(1 - played) * 100}% 0 0)" />
  {/if}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  path {
    stroke: currentColor;
    stroke-width: 2.4;
    fill: none;
    stroke-linecap: round;
  }
  :global([dir="rtl"]) svg {
    transform: scaleX(-1);
  }
</style>
