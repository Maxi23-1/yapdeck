import type { KeyDownEvent } from "@elgato/streamdeck";
import { stopKey } from "../art";
import { deck } from "../deck";
import { DeckAction, warnUnless } from "../key";

export class StopAll extends DeckAction<{}> {
  override readonly manifestId = "com.yapdeck.soundboard.stop";

  protected override draw(): string {
    const latest = deck.state?.playing.at(-1);
    const playback = latest && deck.playback(latest.sound);
    return stopKey(playback ? playback.duration - playback.position : null, this.isFaded);
  }

  protected override moves(): boolean {
    return !!deck.state?.playing.length;
  }

  override onKeyDown({ action }: KeyDownEvent<{}>): void {
    warnUnless(deck.send({ type: "stop" }), action);
  }
}
