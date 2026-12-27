<script module lang="ts">
  // Drawn on a 20 px grid with 1.7 px strokes.
  const PATHS = {
    search: "M9 15a6 6 0 1 0 0-12 6 6 0 0 0 0 12Zm4.4-1.6L17 17",
    plus: "M10 4v12M4 10h12",
    close: "m5 5 10 10M15 5 5 15",
    minimize: "M5 10h10",
    maximize: "M5.5 5.5h9v9h-9z",
    check: "m4.5 10.5 3.7 3.7 7.3-8",
    chevron: "m6 8 4 4 4-4",
    back: "M12 5l-5 5 5 5",
    gear: "M10 12.6a2.6 2.6 0 1 0 0-5.2 2.6 2.6 0 0 0 0 5.2ZM10 2.5v2M10 15.5v2M2.5 10h2M15.5 10h2M4.7 4.7l1.4 1.4M13.9 13.9l1.4 1.4M4.7 15.3l1.4-1.4M13.9 6.1l1.4-1.4",
    mic: "M10 12.5a2.7 2.7 0 0 0 2.7-2.7V5.2a2.7 2.7 0 1 0-5.4 0v4.6a2.7 2.7 0 0 0 2.7 2.7ZM4.8 9.8a5.2 5.2 0 0 0 10.4 0M10 15v2.5",
    micOff: "M12.7 9.2v-4a2.7 2.7 0 0 0-5.2-1M7.3 7.3v2.5a2.7 2.7 0 0 0 4.2 2.2M4.8 9.8a5.2 5.2 0 0 0 8.7 3.8M15 11.2a5 5 0 0 0 .2-1.4M10 15v2.5M3.5 3.5l13 13",
    speaker: "M3.8 7.9v4.2h2.7l4 3.2V4.7l-4 3.2zM13.2 7.7a3.3 3.3 0 0 1 0 4.6M15.2 5.5a6.4 6.4 0 0 1 0 9",
    speakerOff: "M3.8 7.9v4.2h2.7l4 3.2V4.7l-4 3.2zM13.3 8.2l3.6 3.6M16.9 8.2l-3.6 3.6",
    bell: "M5.5 13.5V9a4.5 4.5 0 0 1 9 0v4.5M4 13.5h12M8.6 16.3h2.8",
    ear: "M6.2 7.8a3.9 3.9 0 1 1 7.8 0c0 3-3 3.3-3 5.8a2.1 2.1 0 0 1-4 .9M8.6 8a1.5 1.5 0 0 1 3 0",
    headphones: "M4 13v-2.6a6 6 0 0 1 12 0V13M4 11.8h1.6a1 1 0 0 1 1 1v2.4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1zM16 11.8h-1.6a1 1 0 0 0-1 1v2.4a1 1 0 0 0 1 1h.6a1 1 0 0 0 1-1z",
    people: "M7.6 9.4a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4ZM2.7 16c0-2.7 2.2-4.4 4.9-4.4s4.9 1.7 4.9 4.4M13 4.4a2.7 2.7 0 0 1 0 4.7M14.6 12c1.6.6 2.7 2 2.7 4",
    heart: "M10 16.3S3.4 12.6 3.4 8a3.4 3.4 0 0 1 6.6-1.3A3.4 3.4 0 0 1 16.6 8c0 4.6-6.6 8.3-6.6 8.3Z",
    more: "M5 10h.01M10 10h.01M15 10h.01",
    trash: "M4.5 6h11M8 6V4.2h4V6M6 6l.6 9.8h6.8L14 6",
    pencil: "M4 16l.8-3.3 8-8a1.6 1.6 0 0 1 2.3 0l.2.2a1.6 1.6 0 0 1 0 2.3l-8 8z",
    scissors: "M6 8a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM6 16a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM7.6 7.2 16 14.5M7.6 12.8 16 5.5",
    folder: "M3.5 15.2V5.6a1 1 0 0 1 1-1h3.4l1.7 2h5.9a1 1 0 0 1 1 1v7.6a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z",
    folderOut: "M3.5 15.2V5.6a1 1 0 0 1 1-1h3.4l1.7 2h5.9a1 1 0 0 1 1 1v7.6a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1ZM7.7 11.4h4.6",
    link: "M8.6 11.4a3 3 0 0 0 4.3 0l2.4-2.4a3 3 0 0 0-4.3-4.3L10 5.8M11.4 8.6a3 3 0 0 0-4.3 0L4.7 11A3 3 0 0 0 9 15.3l1-1",
    download: "M10 3.5v9M6.3 9.2l3.7 3.7 3.7-3.7M4 16.3h12",
    upload: "M10 13V4M6.3 7.5 10 3.8l3.7 3.7M4 16.3h12",
    shuffle: "M3.5 6h2.3c3.6 0 4.8 8 8.4 8h2.3M3.5 14h2.3c1.2 0 2.1-.900 2.9-2M11.3 8c.800-1.1 1.7-2 2.9-2h2.3M14.6 4l2 2-2 2M14.6 12l2 2-2 2",
    sort: "M6.5 4.5v11M4 13l2.5 2.5L9 13M13.5 15.5v-11M11 7l2.5-2.5L16 7",
    grid: "M4 4h5v5H4zM11 4h5v5h-5zM4 11h5v5H4zM11 11h5v5h-5z",
    list: "M4 5.5h12M4 10h12M4 14.5h12",
    loop: "M4 9.5V9a3.5 3.5 0 0 1 3.5-3.5H15M13 3.3l2.2 2.2L13 7.7M16 10.5v.500a3.5 3.5 0 0 1-3.5 3.5H5M7 16.7l-2.2-2.2L7 12.3",
    phone: "M6.5 3h7a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM9 14.5h2",
    keyboard: "M3 5.5h14v9H3zM5.8 8.3h.010M8.6 8.3h.010M11.4 8.3h.010M14.2 8.3h.010M7 11.7h6",
    sliders: "M4 6h7M15 6h1M4 14h1M9 14h7M13 8a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM7 16a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z",
    palette: "M10 3.2a6.8 6.8 0 1 0 0 13.6c1.2 0 1.5-.900 1.1-1.7-.500-1 .100-2 1.3-2h1.5a2.9 2.9 0 0 0 2.9-3C16.8 6.2 13.8 3.2 10 3.2ZM6.7 10h.010M8 6.9h.010M12 6.9h.010",
    info: "M10 17a7 7 0 1 0 0-14 7 7 0 0 0 0 14ZM10 9.3v4M10 6.6h.010",
    game: "M6.5 6.5h7a4 4 0 0 1 3.9 4.8l-.5 2.3a1.7 1.7 0 0 1-3 .7l-1.2-1.5H7.3l-1.2 1.5a1.7 1.7 0 0 1-3-.7l-.5-2.3a4 4 0 0 1 3.9-4.8ZM6.3 9.8h2M7.3 8.8v2M12.5 9.8h.010M14 9.8h.010",
    external: "M11.5 4H16v4.5M16 4l-6.5 6.5M13.5 11.5V15a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7.5a1 1 0 0 1 1-1h3.5",
    reset: "M4.5 8.2A6 6 0 1 1 4 11M4.2 4.5v3.9h3.9",
    grip: "M7.5 5h.010M12.5 5h.010M7.5 10h.010M12.5 10h.010M7.5 15h.010M12.5 15h.010",
    warning: "M10 3.5 17.3 16H2.7ZM10 8.5v3.3M10 14h.010",
    bolt: "M11 3 5 11.2h4.3L9 17l6-8.2h-4.3z",
    wave: "M3 10h1.5M6.5 7v6M9.2 4v12M11.9 6.5v7M14.6 8.5v3M17 10h.010",
  } as const;
  const FILLED = {
    play: "M6.5 4.3c0-.8.9-1.3 1.6-.9l8 5.7c.6.4.6 1.3 0 1.7l-8 5.7c-.7.5-1.6 0-1.6-.9z",
    pause: "M6 4.5h2.6v11H6zM11.4 4.5H14v11h-2.6z",
    stop: "M6.5 5h7A1.5 1.5 0 0 1 15 6.5v7a1.5 1.5 0 0 1-1.5 1.5h-7A1.5 1.5 0 0 1 5 13.5v-7A1.5 1.5 0 0 1 6.5 5Z",
    heartFull: "M10 16.3S3.4 12.6 3.4 8a3.4 3.4 0 0 1 6.6-1.3A3.4 3.4 0 0 1 16.6 8c0 4.6-6.6 8.3-6.6 8.3Z",
    record: "M10 15a5 5 0 1 0 0-10 5 5 0 0 0 0 10Z",
  } as const;
  export type IconName = keyof typeof PATHS | keyof typeof FILLED;
</script>

<script lang="ts">
  let { name, size = 18 }: { name: IconName; size?: number } = $props();
  const filled = $derived(name in FILLED);
  const path = $derived({ ...PATHS, ...FILLED }[name]);
  const heavy = $derived(name === "more" || name === "grip");
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 20 20"
  fill={filled ? "currentColor" : "none"}
  stroke={filled ? "none" : "currentColor"}
  stroke-width={heavy ? 2.6 : 1.7}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={path} />
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
