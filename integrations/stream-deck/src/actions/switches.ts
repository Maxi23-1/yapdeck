import type { KeyDownEvent } from "@elgato/streamdeck";
import { effectsKey, hearKey } from "../art";
import { deck } from "../deck";
import { DeckAction, warnUnless } from "../key";

/** On or off: the second state in the manifest is "on". */
abstract class Switch extends DeckAction<{}> {
  protected abstract get isOn(): boolean;
  protected abstract turn(on: boolean): boolean | Promise<boolean>;

  protected override stateOf(): 0 | 1 {
    return this.isOn ? 1 : 0;
  }

  override async onKeyDown({ action, payload }: KeyDownEvent<{}>): Promise<void> {
    const wanted = payload.isInMultiAction ? payload.userDesiredState === 1 : !this.isOn;
    warnUnless(await this.turn(wanted), action);
  }
}

export class VoiceEffects extends Switch {
  override readonly manifestId = "com.yapdeck.soundboard.effects";

  protected override get isOn(): boolean {
    return !!deck.state?.voice.on;
  }

  protected override turn(on: boolean): boolean {
    return deck.send({ type: "voice-on", on });
  }

  protected override draw(): string {
    const { voices, voice: { current } } = deck.state ?? { voices: [], voice: { current: null } };
    const voice = voices.find(({ id }) => id === current) ?? voices[0];
    const look = voice?.look ?? { body: "blob", eyes: "dot", mouth: "smile", top: "none" };
    return effectsKey(look, voice?.color ?? "", this.isOn, this.isFaded);
  }
}

export class HearMyself extends Switch {
  override readonly manifestId = "com.yapdeck.soundboard.hear";

  protected override get isOn(): boolean {
    return !!deck.state?.voice.hearSelf;
  }

  /** Not part of every version of the app, so the answer matters: a refusal shows on the key. */
  protected override turn(on: boolean): Promise<boolean> {
    return deck.ask("hear-self", { on });
  }

  protected override draw(): string {
    return hearKey(this.isOn, deck.state?.accent ?? 9, this.isFaded);
  }
}
