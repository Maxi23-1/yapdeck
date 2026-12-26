import type {
  DialAction,
  DialDownEvent,
  DialRotateEvent,
  DidReceiveSettingsEvent,
  KeyDownEvent,
  TouchTapEvent,
  WillAppearEvent,
  WillDisappearEvent,
} from "@elgato/streamdeck";
import { volumeIcon, volumeKey, type VolumeTarget } from "../art";
import { deck } from "../deck";
import { DeckAction, warnUnless } from "../key";
import { MOST_VOLUME } from "../protocol";

type Settings = { target?: VolumeTarget; direction?: "up" | "down"; step?: number };

const NAMES: Record<VolumeTarget, string> = { monitor: "For me", mic: "For others" };
/** How long the app may take to confirm before its value is believed again. */
const CONFIRMATION = 600;

const targetOf = ({ target }: Settings): VolumeTarget => (target === "mic" ? "mic" : "monitor");
const stepOf = ({ step }: Settings): number => Math.min(50, Math.max(1, Number(step) || 5)) / 100;
const changeOf = (settings: Settings): number => (settings.direction === "down" ? -1 : 1) * stepOf(settings);

export class ChangeVolume extends DeckAction<Settings> {
  override readonly manifestId = "com.yapdeck.soundboard.volume";
  private readonly dials = new Map<string, { dial: DialAction<Settings>; settings: Settings; shown: string }>();
  /** Volumes on their way to the app. A dial turns faster than answers come back. */
  private readonly wanted: Partial<Record<VolumeTarget, { volume: number; until: number }>> = {};
  /** What to go back to when a dial is pressed again after muting. */
  private readonly before: Partial<Record<VolumeTarget, number>> = {};

  private volumeOf(target: VolumeTarget): number {
    const wanted = this.wanted[target];
    if (wanted && wanted.until > performance.now()) return wanted.volume;
    return deck.state?.volume[target] ?? 1;
  }

  private set(target: VolumeTarget, value: number): boolean {
    const volume = Math.round(Math.min(MOST_VOLUME, Math.max(0, value)) * 100) / 100;
    if (!deck.send({ type: "volume", [target]: volume })) return false;
    this.wanted[target] = { volume, until: performance.now() + CONFIRMATION };
    setTimeout(() => this.refresh(), CONFIRMATION + 20);
    this.refresh();
    return true;
  }

  private mute(target: VolumeTarget): boolean {
    const volume = this.volumeOf(target);
    if (volume > 0) this.before[target] = volume;
    return this.set(target, volume > 0 ? 0 : (this.before[target] ?? 1));
  }

  protected override draw(settings: Settings): string {
    const target = targetOf(settings);
    return volumeKey(target, changeOf(settings), this.volumeOf(target), MOST_VOLUME, this.isFaded);
  }

  override onWillAppear(event: WillAppearEvent<Settings>): void {
    const { action, payload } = event;
    if (!action.isDial()) return super.onWillAppear(event);
    this.dials.set(action.id, { dial: action, settings: payload.settings, shown: "" });
    this.refresh();
  }

  override onWillDisappear(event: WillDisappearEvent<Settings>): void {
    this.dials.delete(event.action.id);
    super.onWillDisappear(event);
  }

  override onDidReceiveSettings(event: DidReceiveSettingsEvent<Settings>): void {
    const dial = this.dials.get(event.action.id);
    if (!dial) return super.onDidReceiveSettings(event);
    dial.settings = event.payload.settings;
    this.refresh();
  }

  override onKeyDown({ action, payload }: KeyDownEvent<Settings>): void {
    const target = targetOf(payload.settings);
    warnUnless(this.set(target, this.volumeOf(target) + changeOf(payload.settings)), action);
  }

  override onDialRotate({ action, payload }: DialRotateEvent<Settings>): void {
    const target = targetOf(payload.settings);
    warnUnless(this.set(target, this.volumeOf(target) + payload.ticks * stepOf(payload.settings)), action);
  }

  override onDialDown({ action, payload }: DialDownEvent<Settings>): void {
    warnUnless(this.mute(targetOf(payload.settings)), action);
  }

  override onTouchTap({ action, payload }: TouchTapEvent<Settings>): void {
    warnUnless(this.mute(targetOf(payload.settings)), action);
  }

  protected override refresh(): void {
    super.refresh();
    for (const entry of this.dials.values()) {
      const target = targetOf(entry.settings);
      const volume = this.volumeOf(target);
      const text = this.isFaded ? "Offline" : volume > 0 ? `${Math.round(volume * 100)}%` : "Muted";
      const shown = `${target} ${text}`;
      if (entry.shown === shown) continue;
      entry.shown = shown;
      void entry.dial.setFeedback({
        title: NAMES[target],
        icon: volumeIcon(target, this.isFaded || volume === 0),
        value: text,
        indicator: { value: Math.round((volume / MOST_VOLUME) * 100), enabled: !this.isFaded },
      });
    }
  }
}
