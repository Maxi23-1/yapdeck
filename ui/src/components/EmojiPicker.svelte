<script lang="ts">
  import { t } from "../lib/i18n.svelte";

  let { value, onchange }: { value: string | null; onchange: (emoji: string | null) => void } = $props();

  const CHOICES =
    "😂 🤣 😭 😱 😈 💀 👻 🤡 🤖 👽 💩 🥴 🤯 😴 🤓 😎 🥶 🫠 😡 🙄 👏 👍 👎 🖕 🫡 🙏 💪 🧠 👀 👄 🔥 💥 💨 💦 ⚡ ❄️ 🌪️ 🌈 ⭐ 💖 🐶 🐱 🐸 🐔 🐐 🐮 🐒 🦆 🦗 🐍 🍕 🍔 🌶️ 🍌 🍺 ☕ 🎂 🎉 🎁 🏆 🎮 🎲 🎯 ⚽ 🏀 🥊 🚗 🚨 🚀 ✈️ 📯 🎺 🥁 🎸 🎻 🎹 🎤 🎵 🔔 📢 ⏰ 💣 🔫 🗡️ 🛑 ❌ ✅ ❓ ❗ 💸".split(" ");
</script>

<div class="emoji" role="listbox" aria-label={t("sound.emoji")}>
  <button class="none" role="option" aria-selected={value === null} onclick={() => onchange(null)}>{t("sound.noEmoji")}</button>
  {#each CHOICES as emoji (emoji)}
    <button role="option" aria-selected={value === emoji} onclick={() => onchange(emoji)}>{emoji}</button>
  {/each}
</div>

<style>
  .emoji {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(38px, 1fr));
    gap: 2px;
    max-height: 176px;
    overflow: auto;
    padding: 6px;
    border-radius: 12px;
    background: var(--raised);
  }
  button {
    display: grid;
    place-items: center;
    height: 38px;
    border-radius: 9px;
    font-size: 21px;
  }
  .none {
    grid-column: 1 / -1;
    height: 32px;
    font-size: 13px;
    color: var(--dim);
  }
  button:hover {
    background: var(--hover);
  }
  button[aria-selected="true"] {
    background: var(--hover);
    box-shadow: inset 0 0 0 2px var(--accent);
  }
</style>
