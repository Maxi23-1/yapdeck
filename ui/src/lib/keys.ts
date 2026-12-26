import { app } from "./state.svelte";

const MODIFIERS = ["Control", "Shift", "Alt", "Meta"];

const NAMES: Record<string, string> = {
  Space: "Space",
  Escape: "Esc",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  IntlBackslash: "<",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  NumpadAdd: "Num +",
  NumpadSubtract: "Num -",
  NumpadMultiply: "Num *",
  NumpadDivide: "Num /",
  NumpadDecimal: "Num .",
  NumpadEnter: "Num ↵",
  Enter: "↵",
  Backspace: "⌫",
  Delete: "Del",
  Insert: "Ins",
  PageUp: "PgUp",
  PageDown: "PgDn",
  MouseMiddle: "Mouse 3",
  Mouse4: "Mouse 4",
  Mouse5: "Mouse 5",
};

/** "Ctrl+Shift+KeyA" as people know it: "Ctrl Shift A". */
export function keyParts(hotkey: string): string[] {
  const mac = app.platform === "macos";
  return hotkey.split("+").map((part) => {
    if (part === "Meta") return mac ? "⌘" : "Win";
    if (mac && part === "Alt") return "⌥";
    if (part.startsWith("Key")) return part.slice(3);
    if (part.startsWith("Digit")) return part.slice(5);
    if (/^Numpad\d$/.test(part)) return `Num ${part.slice(6)}`;
    return NAMES[part] ?? part;
  });
}

export function keyLabel(hotkey: string): string {
  return keyParts(hotkey).join(" ");
}

function withModifiers(event: KeyboardEvent | MouseEvent, code: string): string {
  const held = [
    event.ctrlKey && "Ctrl",
    event.shiftKey && "Shift",
    event.altKey && "Alt",
    event.metaKey && "Meta",
  ].filter(Boolean);
  return [...held, code].join("+");
}

/** The hotkey a key press stands for, or null while only modifiers are down. */
export function fromKeyboard(event: KeyboardEvent): string | null {
  if (MODIFIERS.includes(event.key) || !event.code) return null;
  return withModifiers(event, event.code);
}

/** Middle and side buttons can be hotkeys. Left and right have work to do. */
export function fromMouse(event: MouseEvent): string | null {
  const button = { 1: "MouseMiddle", 3: "Mouse4", 4: "Mouse5" }[event.button];
  return button ? withModifiers(event, button) : null;
}

/** Who already uses a hotkey, by name. */
export function keyOwner(hotkey: string, except?: string): string | null {
  for (const item of [...app.sounds, ...app.collections, ...app.voices]) {
    if (item.hotkey === hotkey && item.id !== except) return "title" in item ? item.title : item.name;
  }
  return null;
}
