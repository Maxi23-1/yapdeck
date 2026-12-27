// How long opening takes, for whoever starts the app with YAPDECK_TIMING=1.

import { call } from "./bridge";

const marks: [string, number][] = [["page opened", performance.timeOrigin]];

export function mark(step: string) {
  marks.push([step, performance.timeOrigin + performance.now()]);
}

/** Waits for the first picture and prints everything next to the steps of the Rust side. */
export function report() {
  // The second frame begins once the first one is on its way to the screen.
  requestAnimationFrame(() =>
    requestAnimationFrame(async () => {
      mark("first picture");
      await document.fonts.ready;
      mark("letters in their final shape");
      for (const [step, at] of marks) await call("mark_time", { step, at: Math.round(at) });
    }),
  );
}
