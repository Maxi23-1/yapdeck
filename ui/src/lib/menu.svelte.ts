import type { IconName } from "../components/Icon.svelte";

export interface MenuItem {
  label: string;
  icon?: IconName;
  /** A colour dot instead of an icon. */
  dot?: string;
  /** Only the dot, so that a palette takes a few short rows. The label is its tooltip. */
  swatch?: boolean;
  /** Small text at the end, such as the key that does the same. */
  note?: string;
  checked?: boolean;
  danger?: boolean;
  /** Draws a line above. */
  divided?: boolean;
  /** Keeps the menu open, for lists of switches. */
  stay?: boolean;
  run?: () => void;
  /** A function when the items change while the menu is open. */
  items?: MenuItem[] | (() => MenuItem[]);
}

export interface OpenMenu {
  x: number;
  y: number;
  /** Rises from the anchor instead of dropping, when there is more room above. */
  up: boolean;
  width: number;
  items: () => MenuItem[];
  opener: HTMLElement | null;
}

export const menu = $state<{ open: OpenMenu | null }>({ open: null });

/** Opens at the pointer for a right-click, or under the element that was clicked. */
export function openMenu(event: MouseEvent, items: () => MenuItem[], atPointer = false) {
  event.preventDefault();
  const opener = event.currentTarget as HTMLElement;
  const box = opener.getBoundingClientRect();
  const [x, top, bottom] = atPointer
    ? [event.clientX, event.clientY, event.clientY]
    : [box.left, box.top - 6, box.bottom + 6];
  const up = bottom > innerHeight * 0.6;
  menu.open = { x, y: up ? top : bottom, up, width: atPointer ? 0 : box.width, items, opener };
}

export function closeMenu() {
  menu.open?.opener?.focus?.({ preventScroll: true });
  menu.open = null;
}
