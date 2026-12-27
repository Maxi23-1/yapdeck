<script module lang="ts">
  import type { IconName } from "./Icon.svelte";

  export interface BarAction {
    label: string;
    icon: IconName;
    /** Opens a menu, which hangs from the button. */
    menu?: boolean;
    danger?: boolean;
    run: (event: MouseEvent) => void;
  }
</script>

<script lang="ts">
  // What can be done with the selected sounds, floating over them.
  import { t, tn } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let {
    count,
    actions,
    all,
    editing,
    onall,
    onedit,
    onclose,
  }: {
    count: number;
    /** In order of importance. The panel has them too, so they are left out while it is open. */
    actions: BarAction[];
    /** Everything on screen is selected already. */
    all: boolean;
    /** The panel with every option is open. */
    editing: boolean;
    onall: () => void;
    onedit: () => void;
    onclose: () => void;
  } = $props();
</script>

<div class="bar" data-selection-bar role="toolbar" aria-label={t("sounds.select")}>
  {#if count}
    <span class="count num" role="status">{tn("sounds.selected", count)}</span>
    {#if !editing}
      {#each actions as { label, icon, menu, danger, run } (icon)}
        <button class={{ danger }} aria-label={label} title={label} aria-haspopup={menu ? "menu" : undefined} onclick={run}>
          <Icon name={icon} size={18} /><span class="word">{label}</span>
        </button>
      {/each}
    {/if}
    <button class={["edit", { on: editing }]} aria-label={t("action.edit")} aria-pressed={editing} onclick={onedit}><Icon name="pencil" size={18} /><span class="label">{t("action.edit")}</span></button>
  {:else}
    <span class="hint" role="status">{t("sounds.selectHint")}</span>
    {#if !all}<button class="edit" onclick={onall}>{t("sounds.selectAll")}</button>{/if}
  {/if}
  <button class="close" aria-label={t("action.close")} title="Esc" onclick={onclose}><Icon name="close" size={17} /></button>
</div>

<style>
  .bar {
    position: absolute;
    z-index: 5;
    bottom: 14px;
    inset-inline: 12px;
    display: flex;
    align-items: center;
    gap: 2px;
    width: fit-content;
    max-width: calc(100% - 24px);
    height: 52px;
    margin-inline: auto;
    padding: 0 7px;
    border-radius: 17px;
    background: var(--raised);
    box-shadow: var(--shadow);
    animation:
      rise 0.24s var(--ease),
      settle 0.4s;
  }
  /* The second click of a double click on a pad must not land on a button that just appeared. */
  @keyframes settle {
    0%,
    99% {
      pointer-events: none;
    }
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    flex: none;
    height: 38px;
    min-width: 38px;
    padding: 0 11px;
    border-radius: 11px;
    font-size: 13.5px;
    font-weight: 600;
    white-space: nowrap;
    transition: background 0.12s;
  }
  button:hover {
    background: var(--hover);
  }
  .count,
  .hint {
    padding: 0 12px;
    font-weight: 660;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .danger:hover {
    background: var(--bad);
    color: var(--bg);
  }
  .edit {
    margin-inline-start: 4px;
    padding: 0 14px;
    background: var(--hover);
  }
  .edit:hover {
    background: var(--solid);
    color: var(--on-solid);
  }
  .edit.on {
    background: var(--accent);
    color: var(--ink);
  }
  .close {
    padding: 0;
    color: var(--dim);
  }
  /* The list of sounds is the container. */
  @container (max-width: 860px) {
    .word {
      display: none;
    }
    button:has(.word) {
      padding: 0;
    }
  }
  @container (max-width: 360px) {
    .label {
      display: none;
    }
  }
</style>
