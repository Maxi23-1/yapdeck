// What the user is setting wins over what is reported, until the report has caught up.

export class Held {
  #value = $state<number | null>(null);
  #timer: ReturnType<typeof setTimeout> | undefined;

  over = (reported: number) => this.#value ?? reported;

  set(value: number) {
    this.#value = value;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => (this.#value = null), 400);
  }
}

/** Runs `end` when the button that is being pressed is let go, wherever the pointer is then. */
export function untilUp(end: () => void) {
  const up = () => {
    removeEventListener("pointerup", up);
    removeEventListener("pointercancel", up);
    removeEventListener("blur", up);
    end();
  };
  addEventListener("pointerup", up);
  addEventListener("pointercancel", up);
  addEventListener("blur", up);
}
