import {
  SingletonAction,
  type DidReceiveSettingsEvent,
  type KeyAction,
  type SendToPluginEvent,
  type WillAppearEvent,
  type WillDisappearEvent,
} from "@elgato/streamdeck";
import type { JsonObject, JsonValue } from "@elgato/utils";
import { deck, type Status } from "./deck";
import { answerInspector } from "./inspector";

/** Stream Deck asks plugins to draw a key at most ten times a second. */
const FRAME = 100;

type Shown<T extends JsonObject> = { key: KeyAction<T>; settings: T; image: string; state: 0 | 1 | null };

/** An action whose keys are drawn from the state of the app. */
export abstract class DeckAction<T extends JsonObject> extends SingletonAction<T> {
  abstract override readonly manifestId: string;
  protected readonly shown = new Map<string, Shown<T>>();
  private timer: NodeJS.Timeout | undefined;

  constructor() {
    super();
    deck.on("change", () => this.refresh());
  }

  /** The image for a key. */
  protected abstract draw(settings: T): string;

  /** Whether a key with these settings changes while time passes. */
  protected moves(_settings: T): boolean {
    return false;
  }

  /** Which of the two states from the manifest a key is in, for actions that have two. */
  protected stateOf(_settings: T): 0 | 1 | null {
    return null;
  }

  protected get isFaded(): boolean {
    return deck.status !== "connected";
  }

  override onWillAppear({ action, payload }: WillAppearEvent<T>): void {
    // Keys inside multi actions have no picture of their own.
    if (!action.isKey() || action.isInMultiAction()) return;
    this.shown.set(action.id, { key: action, settings: payload.settings, image: "", state: null });
    this.refresh();
  }

  override onWillDisappear({ action }: WillDisappearEvent<T>): void {
    this.shown.delete(action.id);
  }

  override onDidReceiveSettings({ action, payload }: DidReceiveSettingsEvent<T>): void {
    const shown = this.shown.get(action.id);
    if (!shown) return;
    shown.settings = payload.settings;
    this.refresh();
  }

  override onSendToPlugin({ payload }: SendToPluginEvent<JsonValue, T>): void {
    answerInspector(payload);
  }

  protected refresh(): void {
    for (const shown of this.shown.values()) {
      const state = this.stateOf(shown.settings);
      if (state !== null && state !== shown.state) {
        shown.state = state;
        void shown.key.setState(state);
        shown.image = "";
      }
      const image = this.draw(shown.settings);
      if (image === shown.image) continue;
      shown.image = image;
      void shown.key.setImage(image, state === null ? undefined : { state });
    }
    const isMoving = deck.status === "connected" && [...this.shown.values()].some(({ settings }) => this.moves(settings));
    if (isMoving) this.timer ??= setInterval(() => this.refresh(), FRAME);
    else {
      clearInterval(this.timer);
      this.timer = undefined;
    }
  }
}

/** Shows a warning on the key when the app cannot be reached. */
export function warnUnless(done: boolean, key: { showAlert(): Promise<void> }): void {
  if (!done) void key.showAlert();
}

/** What a key says when there is nothing to draw yet. */
export function excuse(status: Status): string | null {
  if (status === "unpaired") return "Connect to Yapdeck";
  if (status === "badKey") return "Connect again";
  return null;
}
