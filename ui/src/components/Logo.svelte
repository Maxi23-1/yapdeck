<script lang="ts">
  let { size = 26, open = 0.4 }: { size?: number; open?: number } = $props();
</script>

<!-- A pad that talks: the app icon in its simplest form. -->
<svg width={size} height={size} viewBox="0 0 64 64" aria-label="Yapdeck" role="img">
  <rect width="64" height="64" rx="19" fill="#f59fe2" />
  <path d="M0 45q32 10 64-6v6a19 19 0 0 1-19 19H19A19 19 0 0 1 0 45Z" fill="#b8609f" opacity=".32" />
  <ellipse cx="21" cy="23" rx="4.6" ry="6.4" fill="#1d1512" />
  <ellipse cx="43" cy="23" rx="4.6" ry="6.4" fill="#1d1512" />
  <circle cx="22.6" cy="20.6" r="1.6" fill="#fff" />
  <circle cx="44.6" cy="20.6" r="1.6" fill="#fff" />
  <path d="M15 36h34c0 {7 + open * 14}-7 {10 + open * 14}-17 {10 + open * 14}S15 {43 + open * 14} 15 36Z" fill="#1d1512" />
  <path d="M23 {43 + open * 10}q9-5 18 0-3 {4 + open * 2}-9 {4 + open * 2}t-9-{4 + open * 2}Z" fill="#ff7f8c" />
</svg>

<style>
  svg {
    display: block;
  }
</style>
