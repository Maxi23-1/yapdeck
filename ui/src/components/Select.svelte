<script lang="ts" generics="T extends string | number | null">
  import { openMenu } from "../lib/menu.svelte";
  import Icon from "./Icon.svelte";

  let {
    value,
    options,
    label,
    onchange,
  }: {
    value: T;
    options: { value: T; label: string }[];
    label: string;
    onchange: (value: T) => void;
  } = $props();

  const shown = $derived(options.find((option) => option.value === value)?.label ?? "");
</script>

<button
  aria-label="{label}: {shown}"
  aria-haspopup="menu"
  onclick={(event) =>
    openMenu(event, () =>
      options.map((option) => ({
        label: option.label,
        checked: option.value === value,
        run: () => onchange(option.value),
      })),
    )}
>
  <span class="grow clip">{shown}</span>
  <Icon name="chevron" size={16} />
</button>

<style>
  button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    height: 38px;
    padding: 0 10px 0 13px;
    border-radius: 11px;
    background: var(--raised);
    font-weight: 540;
  }
  button:hover {
    background: var(--hover);
  }
</style>
