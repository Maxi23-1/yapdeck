<script module lang="ts">
  import { SvelteMap } from "svelte/reactivity";
  import { call } from "../lib/bridge";
  import { PALETTE, hashColor, paint } from "../lib/palette";

  // Asked for once per program for as long as the mixer is open.
  const icons = new SvelteMap<string, { url: string | null; color: string | null }>();

  async function load(id: string) {
    icons.set(id, { url: null, color: null });
    try {
      const bytes = await call("program_icon", { id });
      if (!bytes?.byteLength) return;
      const file = new Blob([bytes], { type: "image/png" });
      const color = await mainColor(file).catch(() => null);
      icons.set(id, { url: URL.createObjectURL(file), color });
    } catch {
      // The letter stays.
    }
  }

  export function forgetIcons() {
    for (const { url } of icons.values()) if (url) URL.revokeObjectURL(url);
    icons.clear();
  }

  const rgb = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));

  function hue([r, g, b]: number[]): number {
    const high = Math.max(r, g, b);
    const span = high - Math.min(r, g, b) || 1;
    const sector = high === r ? (g - b) / span : high === g ? 2 + (b - r) / span : 4 + (r - g) / span;
    return (sector * 60 + 360) % 360;
  }

  /** The pad colour closest to the one that stands out in an icon, or null if it is grey. */
  async function mainColor(file: Blob): Promise<string | null> {
    const image = await createImageBitmap(file);
    const pen = new OffscreenCanvas(24, 24).getContext("2d")!;
    pen.drawImage(image, 0, 0, 24, 24);
    const { data } = pen.getImageData(0, 0, 24, 24);
    const votes = new Array<number>(PALETTE.length - 1).fill(0);
    const hues = PALETTE.slice(0, -1).map((color) => hue(rgb(color)));
    for (let at = 0; at < data.length; at += 4) {
      const pixel = [data[at], data[at + 1], data[at + 2]];
      const vivid = ((Math.max(...pixel) - Math.min(...pixel)) / 255) * (data[at + 3] / 255);
      if (vivid < 0.25) continue;
      const mine = hue(pixel);
      const away = hues.map((other) => Math.min(Math.abs(other - mine), 360 - Math.abs(other - mine)));
      votes[away.indexOf(Math.min(...away))] += vivid;
    }
    const most = Math.max(...votes);
    return most > 12 ? PALETTE[votes.indexOf(most)] : null;
  }

  export const programColor = (id: string) => icons.get(id)?.color ?? paint(hashColor(id));
</script>

<script lang="ts">
  import { untrack } from "svelte";

  let { id, name }: { id: string; name: string } = $props();
  untrack(() => {
    if (!icons.has(id)) load(id);
  });
  const url = $derived(icons.get(id)?.url);
</script>

{#if url}<img src={url} alt="" draggable="false" />{:else}{[...name][0]?.toUpperCase()}{/if}
