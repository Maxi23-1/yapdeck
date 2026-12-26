import type { KeyDownEvent } from "@elgato/streamdeck";
import { blankKey, voiceKey } from "../art";
import { deck } from "../deck";
import { DeckAction, excuse, warnUnless } from "../key";
import type { Look } from "../protocol";

type Settings = {
  voice?: string;
  /** How the voice looked last, to draw the key before the app is running. */
  name?: string;
  color?: string;
  look?: Look;
};

const PLAIN: Look = { body: "blob", eyes: "dot", mouth: "smile", top: "none" };

export class ChooseVoice extends DeckAction<Settings> {
  override readonly manifestId = "com.yapdeck.soundboard.voice";

  protected override draw({ voice: id, name, color, look }: Settings): string {
    if (!id) return blankKey(excuse(deck.status) ?? "Pick a voice");
    const voice = deck.state?.voices.find((item) => item.id === id);
    if (!voice && deck.status === "connected") return blankKey("Voice is gone");
    return voiceKey(
      voice?.name ?? name ?? "",
      voice?.look ?? look ?? PLAIN,
      voice?.color ?? color ?? "",
      this.isOn(id),
      this.isFaded,
    );
  }

  private isOn(id: string): boolean {
    return !!deck.state?.voice.on && deck.state.voice.current === id;
  }

  override onKeyDown({ action, payload }: KeyDownEvent<Settings>): void {
    const { voice } = payload.settings;
    if (!voice) return warnUnless(false, action);
    // A second press goes back to the own voice, except in a multi action, which must always end the same way.
    const isOff = !payload.isInMultiAction && this.isOn(voice);
    warnUnless(deck.send(isOff ? { type: "voice-on", on: false } : { type: "voice", voice }), action);
  }

  protected override refresh(): void {
    super.refresh();
    for (const shown of this.shown.values()) {
      const voice = deck.state?.voices.find((item) => item.id === shown.settings.voice);
      if (!voice) continue;
      const { name, color, look } = voice;
      const { settings } = shown;
      if (name === settings.name && color === settings.color && JSON.stringify(look) === JSON.stringify(settings.look)) continue;
      shown.settings = { ...settings, name, color, look };
      void shown.key.setSettings(shown.settings);
    }
  }
}
