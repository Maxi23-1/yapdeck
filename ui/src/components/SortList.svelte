<script lang="ts" generics="T extends { key: string | number }">
  // A list that can be put into another order, with the pointer or with Alt and the arrow keys. Only
  // the rows in view are drawn, so a long one costs no more than a short one.
  import { tick, type Snippet } from "svelte";

  let {
    items,
    height = 56,
    label,
    title,
    target = undefined,
    dropping = () => ({}),
    onactivate,
    onmove,
    onremove,
    onmenu,
    header,
    row,
    actions,
    empty,
  }: {
    items: T[];
    height?: number;
    label: string;
    /** What pressing a row does, for screen readers. */
    title: (item: T) => string;
    /** Something from elsewhere would land in front of this row, or at the end if it is null. */
    target?: T["key"] | null;
    /** Marks rows as places to drop something on. */
    dropping?: (item: T) => Record<string, string | number | undefined>;
    onactivate: (item: T) => void;
    /** Leave it out if the order cannot be changed. */
    onmove?: (item: T, before: T | null) => void;
    onremove?: (item: T) => void;
    onmenu?: (event: MouseEvent, item: T, atPointer: boolean) => void;
    /** Scrolls along, above the first row. */
    header?: Snippet;
    row: Snippet<[T]>;
    /** Buttons at the end of a row. */
    actions?: Snippet<[T]>;
    empty?: Snippet;
  } = $props();

  let scroller = $state<HTMLElement | null>(null);
  let sizer = $state<HTMLElement | null>(null);
  let view = $state(0);
  let top = $state(0);
  let head = $state(0);
  /** The row that the Tab key goes to. */
  let current = $state<T["key"] | null>(null);
  let drag = $state.raw<{ key: T["key"]; from: number; to: number; y: number } | null>(null);

  const first = $derived(Math.max(0, Math.floor((top - head) / height) - 2));
  const last = $derived(Math.min(items.length, Math.ceil((top - head + view) / height) + 2));
  const shown = $derived.by(() => {
    const rows = items.slice(first, last).map((item, at) => ({ item, at: first + at }));
    // The one that is dragged comes along, however far the list scrolls.
    if (drag && (drag.from < first || drag.from >= last) && items[drag.from]) rows.push({ item: items[drag.from], at: drag.from });
    return rows;
  });
  const entry = $derived(items.some((item) => item.key === current) ? current : (items[0]?.key ?? null));
  const mark = $derived(target === undefined ? null : target === null ? items.length : items.findIndex((item) => item.key === target));

  function placeOf(at: number): number {
    if (!drag) return at * height;
    if (at === drag.from) return drag.y;
    const shift = at > drag.from && at <= drag.to ? -1 : at < drag.from && at >= drag.to ? 1 : 0;
    return (at + shift) * height;
  }

  function move(from: number, to: number) {
    if (from === to) return;
    const rest = items.toSpliced(from, 1);
    onmove?.(items[from], rest[to] ?? null);
  }

  function grab(start: PointerEvent, item: T, from: number) {
    if (start.button !== 0 || !onmove || !sizer || !scroller) return;
    const list = sizer;
    const frame = scroller;
    const offset = start.clientY - list.getBoundingClientRect().top - from * height;
    let pointer = start.clientY;
    let scrolling = 0;

    const follow = () => {
      const y = Math.min((items.length - 1) * height, Math.max(0, pointer - list.getBoundingClientRect().top - offset));
      drag = { key: item.key, from, y, to: Math.round(y / height) };
    };
    // Goes on while the pointer rests near an edge.
    const scroll = () => {
      const box = frame.getBoundingClientRect();
      const past = Math.min(0, pointer - box.top - 44) + Math.max(0, pointer - box.bottom + 44);
      if (past) {
        frame.scrollTop += past / 4;
        follow();
      }
      scrolling = requestAnimationFrame(scroll);
    };
    const moved = (event: PointerEvent) => {
      pointer = event.clientY;
      if (!drag) {
        if (Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < 6) return;
        scrolling = requestAnimationFrame(scroll);
      }
      follow();
    };
    const end = (event: PointerEvent) => {
      removeEventListener("pointermove", moved);
      removeEventListener("pointerup", end);
      removeEventListener("pointercancel", end);
      cancelAnimationFrame(scrolling);
      if (!drag) return;
      const { to } = drag;
      drag = null;
      // Letting go must not count as pressing the row.
      const swallow = (click: MouseEvent) => click.stopPropagation();
      addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => removeEventListener("click", swallow, { capture: true }));
      if (event.type === "pointerup") move(from, to);
    };
    addEventListener("pointermove", moved);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
  }

  async function focus(at: number) {
    const item = items[Math.min(items.length - 1, Math.max(0, at))];
    if (!item || !scroller) return;
    current = item.key;
    const y = head + items.indexOf(item) * height;
    if (y < scroller.scrollTop) scroller.scrollTop = at <= 0 ? 0 : y;
    else if (y + height > scroller.scrollTop + view) scroller.scrollTop = y + height - view;
    top = scroller.scrollTop;
    await tick();
    sizer?.querySelector<HTMLElement>(`[data-key="${CSS.escape(String(item.key))}"]`)?.focus({ preventScroll: true });
  }

  async function onkeydown(event: KeyboardEvent, item: T, at: number) {
    const step = { ArrowUp: -1, ArrowDown: 1 }[event.key];
    const removes = (event.key === "Delete" || event.key === "Backspace") && onremove;
    if (!step && !removes && event.key !== "Home" && event.key !== "End") return;
    event.preventDefault();
    event.stopPropagation();
    if (step && event.altKey && onmove) {
      const to = Math.min(items.length - 1, Math.max(0, at + step));
      move(at, to);
      await tick();
      focus(items.findIndex((other) => other.key === item.key));
    } else if (step) focus(at + step);
    else if (event.key === "Home") focus(0);
    else if (event.key === "End") focus(items.length - 1);
    else {
      const neighbour = items[at + 1] ?? items[at - 1];
      onremove?.(item);
      current = neighbour?.key ?? null;
      await tick();
      focus(Math.max(0, items.findIndex((other) => other.key === neighbour?.key)));
    }
  }
</script>

<div class="scroller" bind:this={scroller} bind:clientHeight={view} onscroll={(event) => (top = event.currentTarget.scrollTop)}>
  <div bind:clientHeight={head}>{@render header?.()}</div>
  {#if !items.length}{@render empty?.()}{/if}
  <div class={["sizer", { sorting: drag }]} role="list" aria-label={label} bind:this={sizer} style:height="{items.length * height}px">
    {#each shown as { item, at } (item.key)}
      <div
        class={["row", { dragged: drag?.key === item.key }]}
        role="listitem"
        aria-posinset={at + 1}
        aria-setsize={items.length}
        style:height="{height}px"
        style:transform="translateY({placeOf(at)}px)"
        oncontextmenu={(event) => onmenu?.(event, item, true)}
        {...dropping(item)}
      >
        <button
          class="main"
          data-key={item.key}
          tabindex={item.key === entry ? 0 : -1}
          aria-label={title(item)}
          aria-keyshortcuts={[onmove && "Alt+ArrowUp Alt+ArrowDown", onremove && "Delete"].filter(Boolean).join(" ") || undefined}
          onpointerdown={(event) => grab(event, item, at)}
          onfocus={() => (current = item.key)}
          onkeydown={(event) => onkeydown(event, item, at)}
          onclick={() => onactivate(item)}
        >
          {@render row(item)}
        </button>
        {@render actions?.(item)}
      </div>
    {/each}
    {#if mark !== null && mark >= 0}<i class="mark" style:transform="translateY({mark * height}px)"></i>{/if}
  </div>
</div>

<style>
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-block: 0 10px;
    /* The scrollbar takes its room at the end. */
    padding-inline: var(--side, 12px) calc(var(--side, 12px) - 11px);
    scrollbar-gutter: stable;
  }
  .sizer {
    position: relative;
  }
  .row {
    position: absolute;
    top: 0;
    inset-inline: 0;
    display: flex;
    align-items: center;
    border-radius: 14px;
  }
  .row:hover,
  .row:focus-within {
    background: var(--row, var(--raised));
  }
  .sorting .row {
    transition: transform 0.2s var(--ease);
  }
  .sorting .row:not(.dragged) {
    background: none;
  }
  .sorting .dragged {
    z-index: 2;
    background: var(--hover);
    box-shadow: var(--shadow);
    transition: none;
  }
  .main {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    height: 100%;
    padding-inline: 8px;
    border-radius: inherit;
  }
  .main:focus-visible {
    outline-offset: -2px;
  }
  .mark {
    position: absolute;
    top: -2px;
    inset-inline: 6px;
    height: 4px;
    border-radius: 4px;
    background: var(--accent);
    pointer-events: none;
  }
</style>
