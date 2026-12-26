// The parts of docs/REMOTE-API.md this plugin uses.

export type Mode = "restart" | "toggle" | "overlap" | "hold" | "loop";

export type Sound = {
  id: string;
  title: string;
  duration: number;
  color: number | null;
  emoji: string | null;
  collections: string[];
  favorite: boolean;
  mode: Mode;
};

export type Collection = { id: string; name: string; color: number; emoji: string | null };

export type Look = { body: string; eyes: string; mouth: string; top: string };

export type Voice = { id: string; name: string; category: string; color: string; look: Look; favorite: boolean };

export type VoiceState = { on: boolean; current: string | null; hearSelf: boolean };

export type Volume = { monitor: number; mic: number };

export type Playing = {
  id: number;
  sound: string;
  position: number;
  duration: number;
  paused: boolean;
  looping: boolean;
};

export type State = {
  version: string;
  sounds: Sound[];
  collections: Collection[];
  voices: Voice[];
  voice: VoiceState;
  volume: Volume;
  playing: Playing[];
  accent: number;
};

export type Command =
  | { type: "play" | "release"; sound: string }
  | { type: "stop" }
  | { type: "random"; collection: string | null }
  | { type: "voice"; voice: string | null }
  | { type: "voice-on"; on?: boolean }
  | ({ type: "volume" } & Partial<Volume>);

export const MOST_VOLUME = 1.5;
