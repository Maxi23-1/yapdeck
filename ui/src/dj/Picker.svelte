<script module lang="ts">
  import type { IconName } from "../components/Icon.svelte";

  export interface Choice {
    id: string;
    icon: IconName;
    name: string;
    note: string;
    /** Those with a colour are big. */
    color?: string;
    chosen: boolean;
    run: () => void;
  }
</script>

<script lang="ts">
  // A panel of things to choose from, next to the button that opened it. The music and the page go on.
  import Icon from "../components/Icon.svelte";

  let { label, anchor, groups, wide = false, onclose }: { label: string; anchor: HTMLElement; groups: { name?: string; items: Choice[] }[]; wide?: boolean; onclose: () => void } = $props();

  function show(node: HTMLElement) {
    node.showPopover();
    const place = () => {
      const [box, w, h] = [anchor.getBoundingClientRect(), node.offsetWidth, node.offsetHeight];
      const within = (value: number, size: number, room: number) => Math.max(10, Math.min(value, room - size - 10));
      node.style.left = `${within(box.left + box.width / 2 - w / 2, w, innerWidth)}px`;
      const [above, below] = [box.top - h - 8, box.bottom + 8];
      node.style.top = `${above >= 10 ? above : within(below, h, innerHeight)}px`;
    };
    place();
    const watcher = new ResizeObserver(place);
    watcher.observe(node);
    node.querySelector<HTMLElement>("[aria-checked=true]")?.focus();
    return () => {
      watcher.disconnect();
      anchor.focus({ preventScroll: true });
    };
  }

  function keys(event: KeyboardEvent) {
    const by = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!by) return;
    event.preventDefault();
    event.stopPropagation();
    const buttons = [...(event.currentTarget as HTMLElement).querySelectorAll("button")];
    const now = document.activeElement as HTMLElement;
    const box = now.getBoundingClientRect();
    let next: HTMLElement | undefined = buttons[(buttons.indexOf(now as HTMLButtonElement) + by + buttons.length) % buttons.length];
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      // The nearest one in the row above or below.
      const far = (node: HTMLElement) => {
        const to = node.getBoundingClientRect();
        const down = (to.top + to.height / 2 - box.top - box.height / 2) * by;
        return down < 12 ? Infinity : down * 4 + Math.abs(to.left + to.width / 2 - box.left - box.width / 2);
      };
      next = buttons.filter((node) => far(node) < Infinity).sort((a, b) => far(a) - far(b))[0];
    }
    next?.focus();
  }
</script>

<div class={["picker", { wide }]} popover="auto" role="menu" tabindex="-1" aria-label={label} {@attach show} ontoggle={(event) => event.newState === "closed" && onclose()} onkeydown={keys}>
  {#each groups as { name, items }, at (at)}
    {#if name}<h3>{name}</h3>{/if}
    <div class={{ big: items[0]?.color, single: items.length === 1 }}>
      {#each items as { id, icon, name, note, color, chosen, run } (id)}
        <button role="menuitemradio" aria-checked={chosen} style:--color={color} onclick={() => (run(), onclose())}>
          <span class="icon"><Icon name={icon} size={color ? 24 : 19} /></span>
          <span class="words"><strong>{name}</strong><small>{note}</small></span>
          {#if chosen}<span class="tick"><Icon name="check" size={16} /></span>{/if}
        </button>
      {/each}
    </div>
  {/each}
</div>

<style>
  .picker {
    position: fixed;
    inset: auto;
    width: min(440px, calc(100vw - 20px));
    max-height: calc(100vh - 20px);
    margin: 0;
    padding: 12px;
    border: 0;
    border-radius: 24px;
    background: var(--pane);
    color: var(--text);
    box-shadow: var(--shadow), 0 0 0 1px var(--line);
    overflow: auto;
    outline: none;
    animation: rise 0.2s var(--ease);
  }
  .wide {
    width: min(720px, calc(100vw - 20px));
  }
  h3 {
    margin: 14px 6px 8px;
    font-size: 14px;
    font-weight: 680;
  }
  h3:first-child {
    margin-top: 2px;
  }
  .picker > div {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
  }
  .wide .big {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .picker > .single {
    grid-template-columns: minmax(0, 1fr);
  }
  button {
    position: relative;
    display: flex;
    align-items: center;
    gap: 11px;
    min-height: 52px;
    padding: 7px 12px;
    border-radius: 14px;
    background: var(--raised);
    transition: background 0.12s, transform 0.14s var(--ease);
  }
  button:hover {
    background: var(--hover);
  }
  button:active {
    transform: scale(0.97);
  }
  .big button {
    flex-direction: column;
    align-items: flex-start;
    gap: 9px;
    min-height: 116px;
    padding: 13px 13px 12px;
    border-radius: 18px;
    background: var(--color);
    color: var(--ink);
  }
  .big button:hover {
    transform: translateY(-2px);
  }
  .big .words {
    margin-top: auto;
  }
  .words {
    min-width: 0;
  }
  strong,
  small {
    display: block;
    overflow-wrap: anywhere;
  }
  strong {
    font-weight: 680;
    line-height: 17px;
  }
  .big strong {
    font-size: 15.5px;
    font-weight: 740;
    line-height: 19px;
  }
  small {
    margin-top: 1px;
    color: var(--dim);
    font-size: 12.5px;
    font-weight: 520;
    line-height: 15px;
  }
  .big small {
    color: inherit;
    font-weight: 560;
    opacity: 0.78;
  }
  [aria-checked="true"]:not(.big button) {
    background: var(--solid);
    color: var(--on-solid);
  }
  [aria-checked="true"]:not(.big button) small {
    color: inherit;
    opacity: 0.7;
  }
  .tick {
    margin-inline-start: auto;
  }
  .big .tick {
    position: absolute;
    top: 11px;
    inset-inline-end: 11px;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    background: var(--ink);
    color: var(--color);
  }
  @media (max-height: 640px) {
    .big button {
      min-height: 88px;
      gap: 5px;
      padding: 10px 12px;
    }
    button {
      min-height: 44px;
    }
    h3 {
      margin: 9px 6px 6px;
    }
  }
</style>
