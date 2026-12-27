// The pulse of the recordings. Finding it takes a moment, so it is only done for those that
// somebody looks at.

import type { Beats, Id } from "../lib/api";
import { call } from "../lib/bridge";

/** Too short to have a pulse, in seconds. */
export const SHORTEST = 4;
/** Below this it is a guess that would only confuse. */
const SURE = 0.25;

class Pulse {
  #known = $state.raw(new Map<Id, Beats | null>());
  #coming = new Map<Id, Promise<Beats | null>>();

  /** `undefined` while nobody knows yet, `null` if there is none. */
  of(media: Id): Beats | null | undefined {
    return this.#known.get(media);
  }

  find(media: Id): Promise<Beats | null> {
    const known = this.#known.get(media);
    if (known !== undefined) return Promise.resolve(known);
    const coming = this.#coming.get(media);
    if (coming) return coming;
    const search = call("studio_beats", { media })
      .then((beats) => (beats.confidence >= SURE && beats.bpm > 0 ? beats : null), () => null)
      .then((beats) => {
        this.#known = new Map(this.#known).set(media, beats);
        this.#coming.delete(media);
        return beats;
      });
    this.#coming.set(media, search);
    return search;
  }

  forget() {
    this.#known = new Map();
  }
}

export const pulse = new Pulse();
