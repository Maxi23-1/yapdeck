<script lang="ts">
  import { closeMenu, menu, type MenuItem } from "../lib/menu.svelte";
  import Icon from "./Icon.svelte";

  let trail = $state<MenuItem[]>([]);
  let list = $state<HTMLElement | null>(null);
  const items = $derived(trail.at(-1)?.items ?? menu.open?.items() ?? []);

  $effect(() => {
    if (menu.open) trail = [];
  });
  $effect(() => {
    void items.length;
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
    if (event.key === "ArrowDown") buttons[(at + 1) % buttons.length]?.focus();
    else if (event.key === "ArrowUp") buttons.at(at - 1)?.focus();
    else if (event.key === "Escape") closeMenu();
    else return;
    event.preventDefault();
    event.stopPropagation();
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
    return { destroy: () => watcher.disconnect() };
  }
</script>

{#if menu.open}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="veil" onmousedown={closeMenu} oncontextmenu={(e) => (e.preventDefault(), closeMenu())}></div>
  {#key menu.open}
    <div class="menu" role="menu" tabindex="-1" bind:this={list} use:fit {onkeydown} style:min-width="{Math.max(190, menu.open.width)}px">
      {#if trail.length}
        <button class="back" onclick={() => (trail = trail.slice(0, -1))}>
          <Icon name="back" size={16} />{trail.at(-1)!.label}
        </button>
      {/if}
      {#each items as item (item.label)}
        {#if item.divided}<hr />{/if}
        <button
          role={item.checked === undefined ? "menuitem" : "menuitemcheckbox"}
          aria-checked={item.checked}
          class:danger={item.danger}
          onclick={() => choose(item)}
        >
          {#if item.dot}<i style:background={item.dot}></i>
          {:else if item.icon}<Icon name={item.icon} size={17} />{/if}
          <span class="grow clip">{item.label}</span>
          {#if item.checked}<Icon name="check" size={16} />{/if}
          {#if item.items}<span class="more"><Icon name="chevron" size={14} /></span>{/if}
        </button>
      {/each}
    </div>
  {/key}
{/if}

<style>
  .veil {
    position: fixed;
    inset: 0;
    z-index: 90;
  }
  .menu {
    position: fixed;
    z-index: 91;
    max-width: 320px;
    max-height: min(440px, calc(100vh - 16px));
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
