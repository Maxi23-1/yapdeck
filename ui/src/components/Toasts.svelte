<script lang="ts">
  import { dismiss, toasts } from "../lib/state.svelte";
</script>

<div class="toasts" role="status" aria-live="polite">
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
    bottom: 96px;
    z-index: 80;
    display: grid;
    justify-items: center;
    gap: 8px;
    pointer-events: none;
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
