<script lang="ts" generics="T extends string">
  // Ways to do something, each with its icon and colour. One can be chosen after another to compare.
  import Icon, { type IconName } from "../../components/Icon.svelte";

  let {
    label,
    items,
    value,
    busy = false,
    onpick,
  }: { label: string; items: { id: T; name: string; about?: string; icon: IconName; color: string }[]; value: T | null; busy?: boolean; onpick: (id: T) => void } = $props();
</script>

<div class={["looks", { busy }]} role="group" aria-label={label}>
  {#each items as { id, name, about, icon, color } (id)}
    <button aria-pressed={value === id} title={about} style:--color={color} onclick={() => onpick(id)}>
      <Icon name={icon} size={20} /><span>{name}</span>
    </button>
  {/each}
</div>

<style>
  .looks {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 5px;
    transition: opacity 0.2s;
  }
  .busy {
    opacity: 0.6;
  }
  button {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 42px;
    padding: 5px 8px;
    border-radius: 13px;
    background: var(--raised);
    font-size: 13px;
    font-weight: 620;
    line-height: 1.2;
    transition: background 0.14s, color 0.14s, transform 0.14s var(--ease);
  }
  button:hover {
    background: color-mix(in srgb, var(--color) 26%, var(--raised));
  }
  button:active {
    transform: scale(0.97);
  }
  button[aria-pressed="true"],
  button[aria-pressed="true"]:hover {
    background: var(--color);
    color: var(--ink);
  }
  span {
    min-width: 0;
    hyphens: auto;
    overflow-wrap: anywhere;
  }
</style>
