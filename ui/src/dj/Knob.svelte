<script lang="ts">
  // Turned by dragging up and down. Shift is finer, a double click goes back, the wheel works too.
  import { number } from "../lib/i18n.svelte";

  let {
    value,
    min = 0,
    max = 1,
    rest = (min + max) / 2,
    label,
    name,
    color = "var(--text)",
    size = 40,
    killed = false,
    text = (value: number) => `${number(((value - min) / (max - min)) * 100)}%`,
    onsend,
    onkill,
  }: {
    value: number;
    min?: number;
    max?: number;
    /** Where it does nothing. */
    rest?: number;
    label: string;
    /** Written below. */
    name?: string;
    color?: string;
    size?: number;
    killed?: boolean;
    text?: (value: number) => string;
    onsend: (value: number) => void;
    /** Off and on with a right click, or by its name. */
    onkill?: () => void;
  } = $props();

  let held = $state<number | null>(null);
  let release: ReturnType<typeof setTimeout> | undefined;
  let start = { y: 0, value: 0 };
  let turning = false;

  const TURN = 135;
  const shown = $derived(held ?? value);
  const angle = (value: number) => ((value - min) / (max - min)) * TURN * 2 - TURN;
  const point = (degrees: number, radius: number) => {
    const turn = ((degrees - 90) * Math.PI) / 180;
    return [20 + radius * Math.cos(turn), 20 + radius * Math.sin(turn)].map((n) => n.toFixed(2)).join(" ");
  };
  const arc = (a: number, b: number) => {
    const [from, to] = a < b ? [a, b] : [b, a];
    return `M${point(from, 17)}A17 17 0 ${to - from > 180 ? 1 : 0} 1 ${point(to, 17)}`;
  };

  function set(next: number) {
    const near = Math.abs(next - rest) < (max - min) * 0.022;
    held = Math.min(max, Math.max(min, near ? rest : next));
    onsend(held);
    clearTimeout(release);
    if (!turning) release = setTimeout(() => (held = null), 400);
  }

  /** Drawn on top of everything, or the row it is in would cut it off. */
  function bubble(node: HTMLElement) {
    const { left, top, width } = node.parentElement!.getBoundingClientRect();
    node.style.left = `${left + width / 2}px`;
    node.style.top = `${Math.max(26, top)}px`;
    node.showPopover();
  }

  function down(event: PointerEvent) {
    if (event.button !== 0) return;
    const node = event.currentTarget as HTMLElement;
    node.setPointerCapture(event.pointerId);
    start = { y: event.clientY, value: shown };
    turning = true;
  }

  function up() {
    turning = false;
    if (held !== null) release = setTimeout(() => (held = null), 400);
  }

  function move(event: PointerEvent) {
    if (!(event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) return;
    const reach = (max - min) / (event.shiftKey ? 620 : 150);
    set(start.value + (start.y - event.clientY) * reach);
  }

  function key(event: KeyboardEvent) {
    const steps = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
    if (event.key === "Home" || event.key === "Delete") set(rest);
    else if (steps) set(shown + (steps * (max - min)) / 40);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<div class={["knob", { killed }]} style:--color={color} style:--size="{size}px">
  <div
    class="dial"
    role="slider"
    tabindex="0"
    aria-label={label}
    aria-valuemin={min}
    aria-valuemax={max}
    aria-valuenow={shown}
    aria-valuetext={text(shown)}
    title={label}
    onpointerdown={down}
    onpointermove={move}
    onlostpointercapture={up}
    ondblclick={() => set(rest)}
    onkeydown={key}
    onwheel={(event) => (event.preventDefault(), set(shown - (Math.sign(event.deltaY) * (max - min)) / 40))}
    oncontextmenu={(event) => (event.preventDefault(), onkill?.())}
  >
    <svg viewBox="0 0 40 40" aria-hidden="true">
      <path class="track" d={arc(-TURN, TURN)} />
      {#if Math.abs(shown - rest) > (max - min) * 0.004}<path class="value" d={arc(angle(rest), angle(shown))} />{/if}
      <circle cx="20" cy="20" r="12" />
      <path class="mark" d="M{point(angle(shown), 5)}L{point(angle(shown), 10)}" />
    </svg>
    {#if held !== null}<span class="num" popover="manual" {@attach bubble}>{text(shown)}</span>{/if}
  </div>
  {#if name}
    {#if onkill}<button aria-pressed={killed} onclick={onkill}>{name}</button>{:else}<small>{name}</small>{/if}
  {/if}
</div>

<style>
  .knob {
    display: grid;
    justify-items: center;
    gap: 1px;
  }
  .dial {
    position: relative;
    width: var(--size);
    height: var(--size);
    border-radius: 50%;
    touch-action: none;
    cursor: ns-resize;
  }
  svg {
    display: block;
    width: 100%;
    height: 100%;
    fill: none;
    stroke-linecap: round;
  }
  circle {
    fill: var(--hover);
  }
  .dial:hover circle {
    fill: color-mix(in srgb, var(--text) 24%, var(--hover));
  }
  .track {
    stroke: var(--hover);
    stroke-width: 3.6;
  }
  .value {
    stroke: var(--color);
    stroke-width: 3.6;
  }
  .mark {
    stroke: var(--text);
    stroke-width: 3;
  }
  .killed .mark {
    stroke: var(--faint);
  }
  small,
  button {
    font-size: 11.5px;
    font-weight: 600;
    line-height: 16px;
    color: var(--dim);
  }
  button {
    padding: 0 7px;
    border-radius: 6px;
  }
  button:hover {
    background: var(--hover);
    color: var(--text);
  }
  .killed button {
    background: var(--bad);
    color: var(--ink);
  }
  span {
    position: fixed;
    inset: auto;
    margin: 0;
    padding: 2px 8px;
    border: 0;
    border-radius: 7px;
    background: var(--solid);
    color: var(--on-solid);
    font-size: 12px;
    font-weight: 640;
    white-space: nowrap;
    transform: translate(-50%, calc(-100% - 2px));
    pointer-events: none;
  }
</style>
