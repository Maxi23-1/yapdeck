<script lang="ts" generics="T extends { id: string }">
  // Draws only the rows in view, so five thousand sounds cost the same as fifty.
  import type { Snippet } from "svelte";

  let {
    items,
    minWidth,
    height,
    gap = 12,
    room = 0,
    item,
    header,
  }: {
    items: T[];
    minWidth: number;
    height: number;
    gap?: number;
    /** Kept free below the last row, for something that floats there. */
    room?: number;
    item: Snippet<[T, number]>;
    /** Scrolls along, above the first row. */
    header?: Snippet;
  } = $props();

  let width = $state(0);
  let view = $state(0);
  let top = $state(0);
  let head = $state(0);

  const columns = $derived(Math.max(1, Math.floor((width + gap) / (minWidth + gap))));
  const rows = $derived(Math.ceil(items.length / columns));
  const step = $derived(height + gap);
  const first = $derived(Math.max(0, Math.floor((top - head) / step) - 1));
  const last = $derived(Math.min(rows, Math.ceil((top - head + view) / step) + 1));
  const shown = $derived(items.slice(first * columns, last * columns));
</script>

<div class="scroller" style:padding-bottom="{24 + room}px" bind:clientHeight={view} onscroll={(event) => (top = event.currentTarget.scrollTop)}>
  <div bind:clientHeight={head}>{@render header?.()}</div>
  <div class="sizer" bind:clientWidth={width} style:height="{Math.max(0, rows * step - gap)}px">
    <div
      class="cells"
      style:transform="translateY({first * step}px)"
      style:grid-template-columns="repeat({columns}, minmax(0, 1fr))"
      style:grid-auto-rows="{height}px"
      style:gap="{gap}px"
    >
      {#each shown as entry, at (entry.id)}
        {@render item(entry, first * columns + at)}
      {/each}
    </div>
  </div>
</div>

<style>
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 4px 24px 0;
    scrollbar-gutter: stable;
  }
  .sizer {
    position: relative;
  }
  .cells {
    display: grid;
    will-change: transform;
  }
</style>
