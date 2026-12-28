<script lang="ts">
  // A row of buttons that may be longer than there is room for. The wheel, a drag and the arrows at
  // its ends move it, and the arrows show that there is more.
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import { isStill } from "./frames";

  /** `chosen` is what is brought into view when it changes. */
  let { children, chosen }: { children: Snippet; chosen: unknown } = $props();

  let row = $state<HTMLElement | null>(null);
  let [before, after] = $state([false, false]);

  /** Distances from the start of the row, whichever way the language goes. */
  const way = () => (document.documentElement.dir === "rtl" ? -1 : 1);

  function look() {
    if (!row) return;
    const at = row.scrollLeft * way();
    [before, after] = [at > 4, at < row.scrollWidth - row.clientWidth - 4];
  }

  function watch(node: HTMLElement) {
    const sizes = new ResizeObserver(look);
    const items = new MutationObserver(look);
    sizes.observe(node);
    items.observe(node, { childList: true, characterData: true, subtree: true });
    return () => (sizes.disconnect(), items.disconnect());
  }

  $effect(() => {
    void chosen;
    row?.querySelector("[aria-pressed=true]")?.scrollIntoView({ inline: "center", block: "nearest", behavior: isStill() ? "auto" : "smooth" });
  });

  const jump = (by: number) => row?.scrollBy({ left: by * way() * row.clientWidth * 0.7, behavior: isStill() ? "auto" : "smooth" });

  function wheel(event: WheelEvent) {
    if (!row || (!before && !after)) return;
    event.preventDefault();
    // Turned down, the wheel goes on along the row.
    row.scrollLeft += event.deltaX || event.deltaY * way();
  }

  function grab(start: PointerEvent) {
    if (start.button !== 0 || !row || (!before && !after)) return;
    const node = row;
    const from = node.scrollLeft;
    let dragged = false;
    const move = (event: PointerEvent) => {
      const by = event.clientX - start.clientX;
      if (!dragged && Math.abs(by) < 6) return;
      if (!dragged) node.setPointerCapture(event.pointerId);
      dragged = true;
      node.scrollLeft = from - by;
    };
    const end = () => {
      removeEventListener("pointermove", move);
      if (!dragged) return;
      // Letting go after a drag is no click on whatever is there.
      const ignore = (event: Event) => event.stopPropagation();
      addEventListener("click", ignore, true);
      setTimeout(() => removeEventListener("click", ignore, true));
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end, { once: true });
    addEventListener("pointercancel", end, { once: true });
  }
</script>

<div class={["rail", { before, after }]}>
  {#if before}<button class="arrow" aria-label={t("studio.earlier")} title={t("studio.earlier")} onclick={() => jump(-1)}><Icon name="back" size={16} /></button>{/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="row" bind:this={row} {@attach watch} onscroll={look} onwheel={wheel} onpointerdown={grab}>{@render children()}</div>
  {#if after}<button class="arrow last" aria-label={t("studio.later")} title={t("studio.later")} onclick={() => jump(1)}><Icon name="back" size={16} /></button>{/if}
</div>

<style>
  .rail {
    position: relative;
    flex: none;
    margin: 0 12px;
  }
  .row {
    display: flex;
    gap: 4px;
    padding-bottom: 2px;
    overflow-x: auto;
    scrollbar-width: none;
    touch-action: pan-x;
  }
  /* The last button in sight fades out under the arrow. */
  .before .row {
    mask-image: linear-gradient(to right, transparent 28px, #000 56px);
  }
  .after .row {
    mask-image: linear-gradient(to left, transparent 28px, #000 56px);
  }
  .before.after .row {
    mask-image: linear-gradient(to right, transparent 28px, #000 56px, #000 calc(100% - 56px), transparent calc(100% - 28px));
  }
  :global([dir="rtl"]) .before:not(.after) .row {
    mask-image: linear-gradient(to left, transparent 28px, #000 56px);
  }
  :global([dir="rtl"]) .after:not(.before) .row {
    mask-image: linear-gradient(to right, transparent 28px, #000 56px);
  }
  .arrow {
    position: absolute;
    z-index: 1;
    inset-inline-start: -2px;
    top: 0;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 9px;
    background: var(--raised);
  }
  .arrow:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .last {
    inset-inline: auto -2px;
    rotate: 180deg;
  }
  :global([dir="rtl"]) .arrow {
    rotate: 180deg;
  }
  :global([dir="rtl"]) .last {
    rotate: none;
  }
</style>
