<script lang="ts">
  let {
    on,
    label,
    onchange,
    disabled = false,
  }: { on: boolean; label: string; onchange: (on: boolean) => void; disabled?: boolean } = $props();
</script>

<button role="switch" aria-checked={on} aria-label={label} {disabled} onclick={() => onchange(!on)}>
  <i></i>
</button>

<style>
  button {
    flex: none;
    width: 44px;
    height: 26px;
    padding: 3px;
    border-radius: 99px;
    background: var(--hover);
    transition: background 0.18s;
  }
  i {
    display: block;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--faint);
    transition: transform 0.22s var(--ease), background 0.18s;
  }
  button[aria-checked="true"] {
    background: var(--accent);
  }
  button[aria-checked="true"] i {
    background: var(--ink);
    transform: translateX(18px);
  }
  :global([dir="rtl"]) button[aria-checked="true"] i {
    transform: translateX(-18px);
  }
  button:disabled {
    opacity: 0.4;
  }
</style>
