<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";

  let {
    title,
    width = 560,
    tall = false,
    onclose,
    top,
    children,
    footer,
  }: {
    title: string;
    width?: number;
    /** Fills the height, for lists that scroll inside. */
    tall?: boolean;
    onclose: () => void;
    /** Stays in place while the rest scrolls. */
    top?: Snippet;
    children: Snippet;
    footer?: Snippet;
  } = $props();

  function show(node: HTMLDialogElement) {
    node.showModal();
    // Not the close button, which the browser would highlight after a key press.
    if (document.activeElement?.ariaLabel === t("action.close")) node.focus();
  }
</script>

<dialog
  class={{ tall }}
  tabindex="-1"
  {@attach show}
  style:width="min({width}px, calc(100vw - 48px))"
  aria-label={title}
  oncancel={(event) => {
    event.preventDefault();
    onclose();
  }}
  onmousedown={(event) => event.target === event.currentTarget && onclose()}
>
  <div class="box">
    <header>
      <h2 class="grow clip">{title}</h2>
      <button class="btn icon small bare" aria-label={t("action.close")} onclick={onclose}><Icon name="close" /></button>
    </header>
    {#if top}<div class="top">{@render top()}</div>{/if}
    <div class="body">{@render children()}</div>
    {#if footer}<footer>{@render footer()}</footer>{/if}
  </div>
</dialog>

<style>
  dialog {
    max-width: none;
    max-height: calc(100vh - 48px);
    padding: 0;
    border: 0;
    outline: none;
    border-radius: 22px;
    background: var(--pane);
    color: var(--text);
    box-shadow: var(--shadow), 0 0 0 1px var(--line);
    overflow: hidden;
    animation: rise 0.24s var(--ease);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.55);
    animation: fade 0.16s;
  }
  .box {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 48px);
  }
  .tall .box {
    height: calc(100vh - 48px);
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 18px 16px 14px 24px;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 24px 24px;
  }
  .top {
    padding: 0 24px 12px;
    box-shadow: 0 1px 0 var(--line);
  }
  .top + .body {
    padding-top: 16px;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 14px 24px;
    border-top: 1px solid var(--line);
  }
</style>
