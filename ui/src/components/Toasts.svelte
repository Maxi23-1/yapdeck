<script lang="ts">
  import { dismiss, toasts } from "../lib/state.svelte";

  /** Shown again with every message, which puts it on top of a dialog that opened meanwhile. */
  function onTop(node: HTMLElement) {
    if (toasts.length === 0) return;
    node.showPopover();
    return () => node.hidePopover();
  }
</script>

<div class="toasts" popover="manual" {@attach onTop} role="status" aria-live="polite">
  {#each toasts as toast (toast.id)}
    <div class={{ bad: toast.tone === "bad" }}>
      <span>{toast.text}</span>
      {#if toast.action}
        <button
          onclick={() => {
            toast.action?.run();
            dismiss(toast.id);
          }}>{toast.action.label}</button
        >
      {/if}
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    inset-inline: 0;
    top: auto;
    bottom: 96px;
    width: auto;
    margin: 0;
    padding: 0 0 12px;
    border: 0;
    background: none;
    overflow: visible;
    justify-items: center;
    gap: 8px;
    pointer-events: none;
  }
  /* Clear of the bar that floats over the sounds. */
  :global(body:has([data-selection-bar])) .toasts {
    bottom: 156px;
  }
  .toasts:popover-open {
    display: grid;
  }
  div > div {
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: 520px;
    padding: 11px 18px;
    border-radius: 14px;
    background: var(--solid);
    color: var(--on-solid);
    font-weight: 560;
    box-shadow: var(--shadow);
    pointer-events: auto;
    animation: rise 0.22s var(--ease);
  }
  .bad {
    background: #ffb3a7;
    color: #3b0f08;
  }
  button {
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
  }
</style>
