import type { KeyDownEvent, KeyUpEvent } from "@elgato/streamdeck";
import { blankKey, hashColor, randomKey, soundKey } from "../art";
import { deck } from "../deck";
import { DeckAction, excuse, warnUnless } from "../key";

type Settings = {
  source?: "sound" | "random";
  sound?: string;
  /** For random sounds. Left out for the whole library. */
  collection?: string | null;
  /** How the sound looked last, to draw the key before the app is running. */
  title?: string;
  emoji?: string | null;
  color?: number;
};

export class PlaySound extends DeckAction<Settings> {
  override readonly manifestId = "com.yapdeck.soundboard.play";
  /** Which sound each key pressed, as its settings may change before it is let go. */
  private readonly held = new Map<string, string>();

  protected override draw(settings: Settings): string {
    const { source, collection } = settings;
    const problem = excuse(deck.status);
    if (source === "random") {
      if (!collection) return randomKey("Random sound", null, this.isFaded);
      const found = deck.state?.collections.find(({ id }) => id === collection);
      if (deck.state && !found) return blankKey("Collection is gone");
      return randomKey(found?.name ?? settings.title ?? "Random sound", found?.color ?? settings.color ?? null, this.isFaded);
    }
    if (!settings.sound) return blankKey(problem ?? "Pick a sound");
    const sound = deck.sound(settings.sound);
    if (!sound && deck.status === "connected") return blankKey("Sound is gone");
    const playback = deck.playback(settings.sound);
    return soundKey({
      title: sound?.title ?? settings.title ?? "",
      emoji: sound ? sound.emoji : (settings.emoji ?? null),
      color: sound?.color ?? settings.color ?? hashColor(settings.sound),
      playing: playback
        ? {
            // In steps of a pixel, so that long sounds do not redraw the key for nothing.
            part: Math.min(1, playback.position / Math.max(0.05, playback.duration)),
            left: playback.duration - playback.position,
          }
        : null,
      isFaded: this.isFaded,
    });
  }

  protected override moves({ sound }: Settings): boolean {
    const playback = sound ? deck.playback(sound) : undefined;
    return !!playback && !playback.paused;
  }

  override onKeyDown({ action, payload }: KeyDownEvent<Settings>): void {
    const { source, sound, collection } = payload.settings;
    if (source === "random") return warnUnless(deck.send({ type: "random", collection: collection ?? null }), action);
    if (!sound) return warnUnless(false, action);
    const isPlayed = !!deck.sound(sound) && deck.send({ type: "play", sound });
    if (isPlayed) this.held.set(action.id, sound);
    warnUnless(isPlayed, action);
  }

  override onKeyUp({ action }: KeyUpEvent<Settings>): void {
    const sound = this.held.get(action.id);
    if (sound === undefined) return;
    this.held.delete(action.id);
    deck.send({ type: "release", sound });
  }

  protected override refresh(): void {
    super.refresh();
    this.rememberLooks();
  }

  private rememberLooks(): void {
    for (const shown of this.shown.values()) {
      const { source, sound: id, collection } = shown.settings;
      const sound = source === "random" ? undefined : deck.sound(id);
      const group = source === "random" ? deck.state?.collections.find((item) => item.id === collection) : undefined;
      if (!sound && !group) continue;
      const look = sound
        ? { title: sound.title, emoji: sound.emoji, color: sound.color ?? hashColor(sound.id) }
        : { title: group!.name, emoji: group!.emoji, color: group!.color };
      const { title, emoji, color } = shown.settings;
      if (title === look.title && emoji === look.emoji && color === look.color) continue;
      shown.settings = { ...shown.settings, ...look };
      void shown.key.setSettings(shown.settings);
    }
  }
}
