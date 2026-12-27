// Everything on the page that moves is drawn in the same frame, and only while something moves.

type Painter = (time: number) => boolean | void;

const painters = new Set<Painter>();
let frame = 0;

/** Draws now and for as long as it returns true. {@link wake} starts it again. Returns the undo. */
export function painted(painter: Painter): () => void {
  painters.add(painter);
  wake();
  return () => painters.delete(painter);
}

export function wake() {
  frame ||= requestAnimationFrame(() => {
    frame = 0;
    const time = performance.now();
    let more = false;
    for (const painter of painters) if (painter(time)) more = true;
    if (more) wake();
  });
}
