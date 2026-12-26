// The settings panel below the keys. See ui/inspector.js for the other side.
import streamDeck from "@elgato/streamdeck";
import type { JsonObject, JsonValue } from "@elgato/utils";
import { deck, readLink, type Pairing } from "./deck";
import { hashColor, paint, safeColor } from "./art";

function status(): JsonObject {
  return { type: "status", status: deck.status, version: deck.state?.version ?? null };
}

function lists(): JsonObject {
  const { sounds = [], collections = [], voices = [] } = deck.state ?? {};
  return {
    type: "lists",
    sounds: sounds.map(({ id, title, emoji, color }) => ({ id, title, emoji, color: color ?? hashColor(id) })),
    collections: collections.map(({ id, name, emoji, color }) => ({ id, title: name, emoji, color })),
    voices: voices.map(({ id, name, category, color, look }) => ({ id, title: name, category, color: safeColor(color), look })),
    palette: Array.from({ length: 12 }, (_, index) => paint(index)),
  };
}

function tell(message: JsonObject): void {
  if (streamDeck.ui.action) void streamDeck.ui.sendToPropertyInspector(message);
}

export function answerInspector(message: JsonValue): void {
  if (typeof message !== "object" || message === null || Array.isArray(message)) return;
  if (message.type === "hello") {
    tell(status());
    tell(lists());
  } else if (message.type === "pair" && typeof message.link === "string") {
    const pairing = readLink(message.link);
    if (!pairing) return tell({ type: "badLink" });
    void streamDeck.settings.setGlobalSettings<Pairing>(pairing);
    deck.pair(pairing);
    // Pairing again with the same link may not change the status.
    tell(status());
  }
}

export function keepInspectorUpToDate(): void {
  deck.on("status", () => tell(status()));
  deck.on("library", () => tell(lists()));
}
