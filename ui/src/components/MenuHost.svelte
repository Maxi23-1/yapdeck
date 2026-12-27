<script lang="ts">
  import { closeMenu, menu, type MenuItem } from "../lib/menu.svelte";
  import Icon from "./Icon.svelte";

  let trail = $state<MenuItem[]>([]);
  let list = $state<HTMLElement | null>(null);
  const items = $derived.by(() => {
    const inner = trail.at(-1)?.items;
    return (typeof inner === "function" ? inner() : inner) ?? menu.open?.items() ?? [];
  });
  const count = $derived(items.length);

  $effect(() => {
    if (menu.open) trail = [];
  });
  $effect(() => {
    void [trail, count];
    list?.querySelector<HTMLElement>("button")?.focus();
  });

  function choose(item: MenuItem) {
    if (item.items) {
      trail = [...trail, item];
      return;
    }
    if (!item.stay) closeMenu();
    item.run?.();
  }

  function onkeydown(event: KeyboardEvent) {
    const buttons = [...(list?.querySelectorAll<HTMLElement>("button") ?? [])];
    const at = buttons.indexOf(document.activeElement as HTMLElement);
    const inPalette = document.activeElement?.classList.contains("swatch");
    if (event.key === "ArrowDown" || (inPalette && event.key === "ArrowRight")) buttons[(at + 1) % buttons.length]?.focus();
    else if (event.key === "ArrowUp" || (inPalette && event.key === "ArrowLeft")) buttons.at(at - 1)?.focus();
    else if (event.key === "Escape") closeMenu();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  /**
   * An open dialog covers everything outside of it and takes its clicks away, so the menu moves
   * into the dialog it was opened from. As a popover it is drawn on top and never cut off.
   */
  function float(node: HTMLElement) {
    (menu.open?.opener?.closest("dialog") ?? document.body).append(node);
    node.showPopover();
    return () => node.remove();
  }

  /** Slides back inside the window once its real size is known. */
  function fit(node: HTMLElement) {
    const place = () => {
      if (!menu.open) return;
      const { offsetWidth: w, offsetHeight: h } = node;
      const x = Math.max(8, Math.min(menu.open.x, innerWidth - w - 8));
      const y = menu.open.up ? menu.open.y - h : menu.open.y;
      node.style.left = `${x}px`;
      node.style.top = `${Math.max(8, Math.min(y, innerHeight - h - 8))}px`;
    };
    place();
    const watcher = new ResizeObserver(place);
    watcher.observe(node);
    return () => watcher.disconnect();
  }
</script>

{#if menu.open}
  {#key menu.open}
    <div class="layer" popover="manual" {@attach float}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="veil" onmousedown={closeMenu} oncontextmenu={(e) => (e.preventDefault(), closeMenu())}></div>
      <div class="menu" role="menu" tabindex="-1" bind:this={list} {@attach fit} {onkeydown} style:min-width="{Math.max(190, menu.open.width)}px">
        {#if trail.length}
          <button class="back" onclick={() => (trail = trail.slice(0, -1))}>
            <Icon name="back" size={16} />{trail.at(-1)!.label}
          </button>
        {/if}
        <!-- Not keyed by label: two collections, or two words in some language, may share a name. -->
        {#each items as item, at (at)}
          {#if item.divided}<hr />{/if}
          <button class={{ danger: item.danger, swatch: item.swatch }}
            aria-label={item.swatch ? item.label : undefined}
            title={item.swatch ? item.label : undefined}
            role={item.checked === undefined ? "menuitem" : "menuitemcheckbox"}
            aria-checked={item.checked}
            onclick={() => choose(item)}
          >
            {#if item.swatch}<i style:background={item.dot}>{#if item.checked}<Icon name="check" size={16} />{/if}</i>
            {:else}
            {#if item.dot}<i style:background={item.dot}></i>
            {:else if item.icon}<Icon name={item.icon} size={17} />{/if}
            <span class="grow clip">{item.label}</span>
            {#if item.note}<span class="note">{item.note}</span>{/if}
            {#if item.checked}<Icon name="check" size={16} />{/if}
            {#if item.items}<span class="more"><Icon name="chevron" size={14} /></span>{/if}
            {/if}
          </button>
        {/each}
      </div>
    </div>
  {/key}
{/if}

<style>
  .layer {
    position: fixed;
    inset: 0;
    width: auto;
    height: auto;
    margin: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    overflow: visible;
  }
  .veil {
    position: fixed;
    inset: 0;
    z-index: 90;
  }
  .menu {
    position: fixed;
    z-index: 91;
    max-width: 320px;
    max-height: min(520px, calc(100vh - 16px));
    overflow: auto;
    padding: 6px;
    border-radius: 14px;
    background: var(--raised);
    box-shadow: var(--shadow), 0 0 0 1px var(--line);
    animation: fade 0.1s;
    outline: none;
  }
  button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 35px;
    padding: 0 10px;
    border-radius: 9px;
    font-weight: 520;
  }
  button:hover,
  button:focus-visible {
    background: var(--hover);
    outline: none;
  }
  .danger {
    color: var(--bad);
  }
  .swatch {
    display: inline-grid;
    place-items: center;
    width: 36px;
    height: 36px;
    padding: 0;
  }
  .swatch i {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    margin: 0;
    border-radius: 9px;
    color: var(--ink);
  }
  .menu:has(.swatch) {
    display: flex;
    flex-wrap: wrap;
    width: 228px;
  }
  .note {
    flex: none;
    margin-inline-start: 14px;
    color: var(--faint);
    font-size: 12.5px;
    font-weight: 600;
  }
  .back {
    color: var(--dim);
  }
  .more {
    color: var(--faint);
    transform: rotate(-90deg);
  }
  :global([dir="rtl"]) .more {
    transform: rotate(90deg);
  }
  i {
    width: 13px;
    height: 13px;
    margin: 2px;
    border-radius: 5px;
  }
  hr {
    margin: 5px 8px;
    border: 0;
    border-top: 1px solid var(--line);
  }
</style>
