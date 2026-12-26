<script lang="ts">
  // A voice's creature. Drawn from four words, so voices people make get one too.
  import type { Look } from "../lib/api";
  import { shade } from "../lib/palette";

  let {
    look,
    color,
    open = 0,
    lively = false,
  }: { look: Look; color: string; open?: number; lively?: boolean } = $props();

  const id = $props.id();

  const BODIES: Record<string, string> = {
    blob: "M50 14c22 0 34 15 35 34 1 22-9 40-35 40S14 72 15 49c1-20 13-35 35-35Z",
    round: "M50 14a37 37 0 1 1 0 74 37 37 0 0 1 0-74Z",
    square: "M28 16h44a14 14 0 0 1 14 14v44a14 14 0 0 1-14 14H28a14 14 0 0 1-14-14V30a14 14 0 0 1 14-14Z",
    tall: "M50 6c17 0 26 11 26 28v38c0 11-8 17-26 17s-26-6-26-17V34C24 17 33 6 50 6Z",
    wide: "M34 27h32c17 0 28 13 28 30S83 87 66 87H34C17 87 6 74 6 57s11-30 28-30Z",
    spiky: "m50 7 9 13 15-7 1 16 16 1-6 15 13 9-13 9 6 15-16 2-3 15-15-7-7 5-7-5-15 7-3-15-16-2 6-15L2 54l13-9-6-15 16-1 1-16 15 7Z",
    ghost: "M50 10c22 0 33 16 33 37v43c0 2-3 3-5 1l-7-6-8 7c-1 1-3 1-4 0l-9-7-9 7c-1 1-3 1-4 0l-8-7-7 6c-2 2-5 1-5-1V47c0-21 11-37 33-37Z",
    bot: "M24 22h52a8 8 0 0 1 8 8v8h4a4 4 0 0 1 4 4v14a4 4 0 0 1-4 4h-4v18a8 8 0 0 1-8 8H24a8 8 0 0 1-8-8V60h-4a4 4 0 0 1-4-4V42a4 4 0 0 1 4-4h4v-8a8 8 0 0 1 8-8Z",
    drop: "M50 5c5 14 33 29 33 52 0 20-14 31-33 31S17 77 17 57C17 34 45 19 50 5Z",
    cloud: "M30 33c3-13 17-19 29-13 8 3 12 9 13 16 12 1 21 10 21 23 0 15-10 25-24 25H30C16 84 6 75 6 60c0-14 10-25 24-27Z",
    bean: "M40 11c18-5 35 6 38 23 2 13-4 17-3 27 1 14-8 26-25 27-19 1-31-11-32-29-1-22 4-43 22-48Z",
    hex: "M44 11a12 12 0 0 1 12 0l24 14a12 12 0 0 1 6 10v31a12 12 0 0 1-6 10L56 90a12 12 0 0 1-12 0L20 76a12 12 0 0 1-6-10V35a12 12 0 0 1 6-10Z",
  };

  const body = $derived(BODIES[look.body] ?? BODIES.blob);
  const skin = $derived(shade(color, 0.5));
  const dark = $derived(shade(color, -0.2));
  const ink = "#1d1512";
  // In steps, so that background noise does not redraw it all the time.
  const jaw = $derived(Math.round(Math.min(1, Math.max(0, open)) * 12) / 12);
  const drop = $derived(jaw * 15);

  // A timer rather than an endless animation, which would redraw the window sixty or more times a
  // second for as long as it is open.
  let blinking = $state(false);
  $effect(() => {
    if (!lively) return;
    let timer = setTimeout(function blink() {
      blinking = !blinking;
      timer = setTimeout(blink, blinking ? 110 : 2500 + Math.random() * 4000);
    }, 1500);
    return () => clearTimeout(timer);
  });

  function star(x: number): string {
    const points = Array.from({ length: 10 }, (_, n) => {
      const r = n % 2 ? 3.6 : 8.6;
      const a = (n * Math.PI) / 5 - Math.PI / 2;
      return `${(x + r * Math.cos(a)).toFixed(1)} ${(43 + r * Math.sin(a)).toFixed(1)}`;
    });
    return `M${points.join("L")}Z`;
  }
</script>

{#snippet eye(x: number, r: number, pupil: number)}
  <circle cx={x} cy="43" {r} fill="#fff" />
  <circle cx={x + 1} cy="44" r={pupil} fill={ink} />
  <circle cx={x + 2.4} cy="42" r={pupil * 0.32} fill="#fff" />
{/snippet}

<svg viewBox="0 0 100 100" aria-hidden="true">
  <defs><clipPath {id}><path d={body} /></clipPath></defs>

  {#if look.top === "horns"}
    <path d="M27 27C17 22 13 12 16 3c5 8 12 11 21 13ZM73 27c10-5 14-15 11-24-5 8-12 11-21 13Z" fill="#fff4e2" />
  {:else if look.top === "ears"}
    <path d="M22 34 18 5c10 2 19 9 23 17ZM78 34 82 5c-10 2-19 9-23 17Z" fill={skin} />
    <path d="m26 25-3-12c5 2 9 5 11 9ZM74 25l3-12c-5 2-9 5-11 9Z" fill={dark} />
  {:else if look.top === "antenna"}
    <path d="M50 18V4" stroke={ink} stroke-width="3" />
    <circle cx="50" cy="4" r="5" fill="#fff" stroke={ink} stroke-width="2.4" />
  {:else if look.top === "bolt"}
    <path d="M54-2 41 13h8l-4 11 15-15h-9Z" fill="#fff" stroke={ink} stroke-width="2" stroke-linejoin="round" />
  {:else if look.top === "mohawk"}
    <path d="M36 22c-3-9 1-12 1-19 5 2 6 6 7 9 0-6 3-9 6-13 3 4 6 7 6 13 1-3 2-7 7-9 0 7 4 10 1 19Z" fill={ink} />
  {/if}

  <path d={body} fill={shade(color, 0.3)} />
  <g clip-path="url(#{id})">
    <path d={body} fill={skin} transform="translate(-2.5 -3.5)" />
    <ellipse cx="33" cy="24" rx="13" ry="6" fill="#fff" opacity="0.34" transform="rotate(-24 33 24)" />
  </g>

  <g class={["eyes", { blinking }]}>
    {#if look.eyes === "big"}
      {@render eye(35, 11.5, 6)}{@render eye(64, 11.5, 6)}
    {:else if look.eyes === "sleepy" || look.eyes === "tired"}
      {@render eye(36, 8.5, 4.2)}{@render eye(64, 8.5, 4.2)}
      <path d="M26 43a10 10 0 0 1 20 0ZM54 43a10 10 0 0 1 20 0Z" fill={shade(color, 0.08)} />
      {#if look.eyes === "tired"}
        <path d="M30 55q6 3 12 0M58 55q6 3 12 0" stroke={dark} stroke-width="2.4" fill="none" stroke-linecap="round" />
      {/if}
    {:else if look.eyes === "angry"}
      {@render eye(36, 8, 4.2)}{@render eye(64, 8, 4.2)}
      <path d="M25 31 46 40M75 31 54 40" stroke={ink} stroke-width="5" stroke-linecap="round" />
    {:else if look.eyes === "cyclops"}
      {@render eye(50, 15, 8)}
    {:else if look.eyes === "three"}
      {@render eye(28, 7, 3.8)}{@render eye(50, 8.5, 4.6)}{@render eye(72, 7, 3.8)}
    {:else if look.eyes === "visor"}
      <rect x="21" y="34" width="58" height="17" rx="8.5" fill={ink} />
      <rect x="27" y="39" width="22" height="6" rx="3" fill={color} />
    {:else if look.eyes === "wink"}
      {@render eye(36, 9, 5)}
      <path d="M56 44q8-8 16 0" stroke={ink} stroke-width="4" fill="none" stroke-linecap="round" />
    {:else if look.eyes === "spiral"}
      {#each [35, 65] as x (x)}
        <circle cx={x} cy="43" r="10.5" fill="#fff" />
        <path d="M{x} 43a2 2 0 0 1 4 0a4 4 0 0 1-8 0a6 6 0 0 1 12 0a8 8 0 0 1-8 7" stroke={ink} stroke-width="2.2" fill="none" stroke-linecap="round" />
      {/each}
    {:else if look.eyes === "star"}
      <path d="{star(36)}{star(65)}" fill="#fff" stroke={ink} stroke-width="2.4" stroke-linejoin="round" />
    {:else if look.eyes === "cross"}
      <path d="m30 37 12 12M42 37 30 49M58 37l12 12M70 37 58 49" stroke={ink} stroke-width="4.2" stroke-linecap="round" />
    {:else}
      <ellipse cx="37" cy="43" rx="4.6" ry="6" fill={ink} /><ellipse cx="63" cy="43" rx="4.6" ry="6" fill={ink} />
      <circle cx="38.5" cy="40.5" r="1.5" fill="#fff" /><circle cx="64.5" cy="40.5" r="1.5" fill="#fff" />
    {/if}
  </g>

  {#if look.mouth === "flat"}
    <rect x="38" y={65 - drop / 3} width="24" height={4 + drop} rx={Math.min(6, 2 + drop / 2)} fill={ink} />
  {:else if look.mouth === "zigzag"}
    <path
      d="M31 64l6 {5 + drop} 6-{5 + drop / 2} 7 {5 + drop} 7-{5 + drop / 2} 6 {5 + drop / 2} 6-{5 + drop}"
      stroke={ink} stroke-width="4" fill={jaw > 0.1 ? ink : "none"} stroke-linejoin="round" stroke-linecap="round"
    />
  {:else if look.mouth === "grill"}
    <rect x="31" y="60" width="38" height={13 + drop * 0.7} rx="4" fill={ink} />
    <path d="M40.5 60v{13 + drop * 0.7}M50 60v{13 + drop * 0.7}M59.5 60v{13 + drop * 0.7}" stroke={skin} stroke-width="2.6" />
  {:else if look.mouth === "beak"}
    <path d="M50 53 34 {64 - drop / 4}h32Z" fill="#ffb43d" stroke={ink} stroke-width="2.4" stroke-linejoin="round" />
    <path d="M37 {66 + drop / 4}h26L50 {75 + drop}Z" fill="#f0992a" stroke={ink} stroke-width="2.4" stroke-linejoin="round" />
  {:else if look.mouth === "small"}
    <ellipse cx="50" cy={65 + drop / 4} rx={4 + jaw * 3} ry={3.4 + drop / 2} fill={ink} />
  {:else if look.mouth === "open"}
    <path d="M35 60h30c0 {13 + drop}-6 {19 + drop}-15 {19 + drop}S35 {73 + drop} 35 60Z" fill={ink} />
    <ellipse cx="50" cy={74 + drop * 0.8} rx="8" ry="4.5" fill="#ff7f8c" />
  {:else}
    <path d="M33 61q17 {9 - jaw * 7} 34 0q-1 {15 + drop}-17 {15 + drop}T33 61Z" fill={ink} />
    {#if look.mouth === "fangs"}
      <path d="M38 63.5l3.5 {8 + drop / 4} 3.5-6.5ZM62 63.5l-3.5 {8 + drop / 4}-3.5-6.5Z" fill="#fff" />
    {:else if look.mouth === "teeth"}
      <path d="M36 63q14 6 28 0l-2 6q-12 4-24 0Z" fill="#fff" />
    {:else if look.mouth === "tongue"}
      <path d="M43 70h15v{6 + drop}a7.5 7.5 0 0 1-15 0Z" fill="#ff7f8c" />
    {/if}
  {/if}

  {#if look.top === "halo"}
    <ellipse cx="50" cy="7" rx="21" ry="5.5" fill="none" stroke="#fff3b0" stroke-width="4.5" />
  {:else if look.top === "headset"}
    <path d="M14 50C12 22 28 8 50 8s38 14 36 42" stroke={ink} stroke-width="5" fill="none" />
    <rect x="7" y="43" width="12" height="21" rx="6" fill={ink} /><rect x="81" y="43" width="12" height="21" rx="6" fill={ink} />
    <path d="M13 62c0 12 8 17 19 17" stroke={ink} stroke-width="3.4" fill="none" stroke-linecap="round" />
    <circle cx="33" cy="79" r="4" fill={ink} />
  {:else if look.top === "tophat"}
    <path d="M33 21V-3a3 3 0 0 1 3-3h28a3 3 0 0 1 3 3v24Z" fill={ink} /><rect x="33" y="10" width="34" height="6" fill={color} />
    <rect x="21" y="18" width="58" height="7" rx="3.5" fill={ink} />
  {:else if look.top === "crown"}
    <path d="m29 24-4-22 13 10L50-3l12 15L75 2l-4 22Z" fill="#ffd44d" stroke={ink} stroke-width="2.6" stroke-linejoin="round" />
  {:else if look.top === "cap"}
    <path d="M22 28C24 10 36 3 51 3s26 8 27 25Z" fill={ink} /><path d="M60 22h33a4 4 0 0 1 0 8H56Z" fill={ink} />
  {:else if look.top === "leaf"}
    <path d="M50 17C49 8 54-1 67-3c1 12-6 18-17 20Z" fill="#7fd07f" stroke={ink} stroke-width="2.2" /><path d="M50 18c3-7 7-11 12-15" stroke={ink} stroke-width="1.8" fill="none" />
  {/if}
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
  }
  .eyes {
    transform-origin: 50% 43px;
  }
  .blinking {
    transform: scaleY(0.08);
  }
</style>
