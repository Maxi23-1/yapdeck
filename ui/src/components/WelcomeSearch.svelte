<script lang="ts">
  // The page that finds sounds online, laid over the welcome tour with a way back.
  import { t } from "../lib/i18n.svelte";
  import { menu } from "../lib/menu.svelte";
  import { app } from "../lib/state.svelte";
  import Haul from "./Haul.svelte";

  let { color, onclose }: { color: string; onclose: () => void } = $props();
</script>

<svelte:window onkeydown={(event) => event.key === "Escape" && !app.sheet && !menu.open && onclose()} />

<div class="over" role="dialog" aria-modal="true" aria-label={t("add.online")}>
  <h1>{t("add.online")}</h1>
  {#await import("../views/Discover.svelte") then { default: Discover }}<Discover />{/await}
  <footer style:background={color}>
    <Haul />
    <button class="btn big" onclick={onclose}>{t("welcome.back")}</button>
  </footer>
</div>

<style>
  .over {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    animation: rise 0.3s var(--ease);
  }
  h1 {
    padding: 22px 24px 8px;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    flex: none;
    margin: 0 12px 12px;
    padding: 14px 14px 14px 22px;
    border-radius: 22px;
    color: var(--ink);
  }
  footer .btn,
  footer .btn:hover {
    background: var(--ink);
    color: #fff;
  }
  footer .btn:hover {
    opacity: 0.86;
  }
</style>
