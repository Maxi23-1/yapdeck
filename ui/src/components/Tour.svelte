<script lang="ts">
  // A creature that explains a page the first time it is opened. What it says is in lib/tours.ts.
  import { onMount, untrack } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { PALETTE } from "../lib/palette";
  import { app, saveSettings } from "../lib/state.svelte";
  import { TOURS, type Step } from "../lib/tours";
  import Yapper from "./Yapper.svelte";

  /** The page is made anew with this, so it never changes. */
  let { page }: { page: string } = $props();

  // svelte-ignore state_referenced_locally
  const tour = TOURS[page];
  /** The page gets this long to show what is to be explained. */
  const LOOKS = 12;
  const EVERY = 250;
  const EDGE = 14;

  let steps = $state.raw<Step[]>([]);
  let at = $state(0);
  let hole = $state.raw({ x: 0, y: 0, w: 0, h: 0 });
  let place = $state.raw({ x: 0, y: 0, tail: 0, side: "" });
  let bubble = $state<HTMLElement | null>(null);
  let open = $state(0.2);
  const step = $derived(steps[at]);
  const last = $derived(at === steps.length - 1);

  const find = (name: string) => document.querySelector<HTMLElement>(`[data-tour="${name}"]`);

  onMount(() => {
    if (!tour || app.settings.seen.includes(page)) return;
    let looks = 0;
    const timer = setInterval(() => {
      const there = tour.steps.filter(({ at }) => find(at));
      looks++;
      if (app.sheet) return;
      if (there.length < tour.steps.length && looks < LOOKS) return;
      clearInterval(timer);
      steps = there;
    }, EVERY);
    return () => clearInterval(timer);
  });

  function finish() {
    steps = [];
    saveSettings({ seen: [...new Set([...app.settings.seen, page])] });
  }

  const next = () => (last ? finish() : at++);

  /** Puts the bubble where there is room for it, next to what it is about. */
  function settle() {
    const node = step && find(step.at);
    if (!node || !bubble) return;
    const box = node.getBoundingClientRect();
    const pad = 7;
    const x = Math.max(6, box.left - pad);
    const y = Math.max(6, box.top - pad);
    const spot = { x, y, w: Math.min(innerWidth - 6, box.right + pad) - x, h: Math.min(innerHeight - 6, box.bottom + pad) - y };
    hole = spot;

    const [w, h] = [bubble.offsetWidth, bubble.offsetHeight];
    const within = (value: number, size: number, room: number) => Math.max(EDGE, Math.min(value, room - size - EDGE));
    const [middle, centre] = [spot.x + spot.w / 2, spot.y + spot.h / 2];
    const gap = 20;
    // The creature looks over the top of the bubble.
    const head = 66;
    const across = within(middle - w / 2, w, innerWidth);
    const down = within(centre - h / 2, h, innerHeight);
    const tailAcross = Math.max(34, Math.min(middle - across, w - 34));
    const tailDown = Math.max(34, Math.min(centre - down, h - 34));
    if (spot.y + spot.h + gap + head + h + EDGE <= innerHeight) place = { x: across, y: spot.y + spot.h + gap + head, tail: 0, side: "" };
    else if (spot.y - gap - h - head >= EDGE) place = { x: across, y: spot.y - gap - h, tail: tailAcross, side: "bottom" };
    else if (spot.x + spot.w + gap + w + EDGE <= innerWidth) place = { x: spot.x + spot.w + gap, y: Math.max(head + EDGE, down), tail: tailDown, side: "left" };
    else if (spot.x - gap - w >= EDGE) place = { x: spot.x - gap - w, y: Math.max(head + EDGE, down), tail: tailDown, side: "right" };
    else place = { x: across, y: innerHeight - h - 40, tail: 0, side: "" };
  }

  $effect(() => {
    if (!step) return;
    untrack(settle);
    // It says something, and then it is quiet.
    let words = 0;
    const talk = setInterval(() => {
      open = words % 2 ? 0.25 : 0.55 + Math.random() * 0.45;
      if (++words > 9) {
        open = 0.2;
        clearInterval(talk);
      }
    }, 110);
    return () => clearInterval(talk);
  });

  function show(node: HTMLDialogElement) {
    node.showModal();
    node.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== "Enter" && event.key !== "ArrowRight" && event.key !== " ") return;
    if (event.target instanceof HTMLButtonElement) return;
    event.preventDefault();
    next();
  }
</script>

<svelte:window onresize={settle} />

{#if tour && step}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <dialog
    tabindex="-1"
    {@attach show}
    {onkeydown}
    oncancel={(event) => (event.preventDefault(), finish())}
    onclick={(event) => bubble && !bubble.contains(event.target as Node) && finish()}
    aria-label={t("app.tips")}
  >
    <div class={["hole", { moves: at }]} style:left="{hole.x}px" style:top="{hole.y}px" style:width="{hole.w}px" style:height="{hole.h}px"></div>
    <div class={["bubble", { moves: at }]} bind:this={bubble} style:--tint={PALETTE[tour.color]} style:transform="translate({place.x}px, {place.y}px)">
      <div class="creature" aria-hidden="true"><div><Yapper look={tour.look} color={PALETTE[tour.color]} {open} lively /></div></div>
      {#if place.side}<i class={place.side} style:--at="{place.tail}px"></i>{/if}
      <p aria-live="polite">{t(step.text)}</p>
      <div class="foot">
        {#if steps.length > 1}
          <span class="dots" aria-label={t("welcome.step", { step: at + 1, total: steps.length })}>{#each steps as { at: name }, index (name)}<b class={{ on: index === at }}></b>{/each}</span>
        {/if}
        {#if !last}<button class="skip" onclick={finish}>{t("tour.skip")}</button>{/if}
        <button class="next" onclick={next}>{t(last ? "tour.done" : "action.next")}</button>
      </div>
    </div>
  </dialog>
{/if}

<style>
  dialog {
    position: fixed;
    inset: 0;
    width: 100%;
    height: 100%;
    max-width: none;
    max-height: none;
    padding: 0;
    border: 0;
    outline: none;
    background: none;
    overflow: hidden;
    animation: fade 0.2s;
  }
  dialog::backdrop {
    background: none;
  }
  .hole {
    position: absolute;
    border-radius: 22px;
    box-shadow: 0 0 0 200vmax rgb(8 8 10 / 0.68);
  }
  .hole.moves {
    transition:
      left 0.42s var(--ease),
      top 0.42s var(--ease),
      width 0.42s var(--ease),
      height 0.42s var(--ease);
  }
  .bubble {
    position: absolute;
    top: 0;
    /* The place is worked out from the left, whatever the language. */
    left: 0;
    width: min(330px, calc(100vw - 28px));
    padding: 22px 18px 16px 24px;
    border-radius: 28px;
    background: var(--tint);
    color: var(--ink);
  }
  .bubble.moves {
    transition: transform 0.42s var(--ease);
  }
  .creature {
    position: absolute;
    bottom: calc(100% - 1px);
    inset-inline-start: 30px;
    width: 104px;
    height: 72px;
    /* Cut off where the bubble begins, but not above, where it may wear a hat. */
    clip-path: inset(-60px -20px 0);
  }
  .creature div {
    width: 104px;
    height: 104px;
    animation: peek 0.5s var(--ease) 0.1s backwards;
  }
  @keyframes peek {
    from {
      transform: translateY(80px) rotate(-12deg);
    }
  }
  i {
    position: absolute;
    width: 24px;
    height: 24px;
    border-radius: 6px;
    background: var(--tint);
    transform: rotate(45deg);
  }
  .bottom {
    bottom: -9px;
    left: calc(var(--at) - 12px);
  }
  .left {
    left: -9px;
    top: calc(var(--at) - 12px);
  }
  .right {
    right: -9px;
    top: calc(var(--at) - 12px);
  }
  p {
    position: relative;
    font-size: 18px;
    font-weight: 660;
    line-height: 1.32;
    letter-spacing: -0.015em;
    text-wrap: pretty;
  }
  .foot {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
    margin-top: 18px;
  }
  .dots {
    display: flex;
    gap: 5px;
    margin-inline-end: auto;
  }
  b {
    width: 8px;
    height: 8px;
    border-radius: 8px;
    background: var(--ink);
    opacity: 0.24;
    transition:
      width 0.3s var(--ease),
      opacity 0.3s;
  }
  b.on {
    width: 22px;
    opacity: 1;
  }
  button {
    height: 40px;
    padding: 0 16px;
    border-radius: 13px;
    font-size: 14.5px;
    font-weight: 660;
    transition: background 0.12s, transform 0.12s var(--ease);
  }
  button:active {
    transform: scale(0.96);
  }
  .skip:hover {
    background: rgb(23 19 15 / 0.1);
  }
  .next {
    padding: 0 20px;
    background: var(--ink);
    color: #fff;
  }
  .next:hover {
    background: #3a322a;
  }
  button:focus-visible {
    outline-color: var(--ink);
  }
</style>
