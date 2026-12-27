<script module lang="ts">
  // Ranges that go past 100% give their lower half to 0 to 100%, so the normal level is in the middle.
  export const toBoost = (value: number, max: number) => (value <= 1 ? value / 2 : 0.5 + (value - 1) / (max - 1) / 2);

  /** `snap` pulls towards 100%. Not for the keyboard, which could never leave it. */
  export function fromBoost(track: number, max: number, snap: boolean): number {
    if (snap && Math.abs(track - 0.5) < 0.025) return 1;
    const value = track <= 0.5 ? track * 2 : 1 + (track - 0.5) * 2 * (max - 1);
    return Math.min(max, Math.round(value * 100) / 100);
  }
</script>

<script lang="ts">
  let {
    value,
    min = 0,
    max = 1,
    step = 0.01,
    label,
    reset,
    log = false,
    boost = false,
    text,
    oninput,
    onchange,
  }: {
    value: number;
    min?: number;
    max?: number;
    step?: number;
    label: string;
    /** Double-click returns here. */
    reset?: number;
    log?: boolean;
    /** For volumes that go past 100%, which then sits in the middle. */
    boost?: boolean;
    /** Spoken by screen readers. */
    text?: string;
    oninput: (value: number) => void;
    onchange?: (value: number) => void;
  } = $props();

  const unit = $derived(log || boost);
  let pointing = false;
  let unsaved: number | null = null;

  function move(input: HTMLInputElement) {
    const next = fromTrack(input.valueAsNumber);
    if (boost && next === 1) input.value = "0.5";
    unsaved = next;
    oninput(next);
  }

  // Moving the thumb while it snaps can keep the browser from sending "change", so letting go counts too.
  function commit() {
    pointing = false;
    if (unsaved !== null) onchange?.(unsaved);
    unsaved = null;
  }

  // Logarithmic ranges move evenly by ear, so the native control works on 0 to 1 for them.
  const toTrack = (v: number) => (boost ? toBoost(v, max) : log ? Math.log(v / min) / Math.log(max / min) : v);
  const fromTrack = (v: number) => {
    if (boost) return fromBoost(v, max, pointing);
    const real = log ? min * (max / min) ** v : v;
    return Math.min(max, Math.max(min, Math.round(real / step) * step));
  };
  const low = $derived(unit ? 0 : min);
  const high = $derived(unit ? 1 : max);
  const track = $derived(toTrack(value));
  const zero = $derived(!unit && min < 0 && max > 0 ? -min / (max - min) : 0);
  const at = $derived((track - low) / (high - low));
</script>

<input
  type="range"
  aria-label={label}
  aria-valuetext={text}
  min={low}
  max={high}
  step={boost ? 0.005 : log ? 0.001 : step}
  value={track}
  class={{ boost }}
  style:--from="{Math.min(zero, at) * 100}%"
  style:--to="{Math.max(zero, at) * 100}%"
  onpointerdown={() => {
    pointing = true;
    addEventListener("pointerup", commit, { once: true });
  }}
  onkeydown={() => (pointing = false)}
  oninput={(event) => move(event.currentTarget)}
  onchange={commit}
  ondblclick={() => {
    if (reset === undefined) return;
    oninput(reset);
    onchange?.(reset);
  }}
/>

<style>
  input {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 22px;
    margin: 0;
    background: none;
    --fill: linear-gradient(
      to right,
      var(--track, var(--hover)) var(--from),
      var(--tone, var(--accent)) var(--from) var(--to),
      var(--track, var(--hover)) var(--to)
    );
  }
  .boost {
    background: linear-gradient(var(--faint), var(--faint)) center / 2px 16px no-repeat;
  }
  :global([dir="rtl"]) input:not(:global([dir="ltr"] *)) {
    --fill: linear-gradient(
      to left,
      var(--track, var(--hover)) var(--from),
      var(--tone, var(--accent)) var(--from) var(--to),
      var(--track, var(--hover)) var(--to)
    );
  }
  input::-webkit-slider-runnable-track {
    height: 6px;
    border-radius: 9px;
    background: var(--fill);
  }
  input::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -5px;
    border-radius: 50%;
    background: var(--knob, var(--text));
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.4);
    transition: transform 0.12s var(--ease);
  }
  input:active::-webkit-slider-thumb {
    transform: scale(1.2);
  }
</style>
