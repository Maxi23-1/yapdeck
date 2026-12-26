import { EventEmitter } from "node:events";
import WebSocket from "ws";
import type { Command, Playing, Sound, State } from "./protocol";

/** Where the app is and the key to it, as read from the link it shows. */
export type Pairing = { address: string; key: string };

export type Status = "unpaired" | "connecting" | "connected" | "offline" | "badKey";

const BAD_KEY = 4401;
const RETRIES = [1000, 2000, 4000, 8000, 10000];
/** A computer that is switched off never answers, not even with a refusal. */
const PATIENCE = 5000;
/** The app sends a ping every 20 seconds. */
const SILENCE = 50000;

/** Reads the link the app shows. Null if it is something else. */
export function readLink(text: string): Pairing | null {
  let url: URL;
  try {
    const link = text.trim();
    url = new URL(/^https?:\/\//i.test(link) ? link : `http://${link}`);
  } catch {
    return null;
  }
  const key = url.searchParams.get("key");
  return key && /^[\w-]{8,128}$/.test(key) ? { address: url.host, key } : null;
}

/**
 * The link holds the address of the computer in the network, which changes when the router says so.
 * 127.0.0.1 does not, so that is tried first.
 */
function addressesOf({ address }: Pairing): string[] {
  const port = address.split(":")[1] ?? "80";
  return [...new Set([`127.0.0.1:${port}`, address])];
}

type Events = {
  /** The app answered at another address than the one in the link. */
  moved: [Pairing];
  status: [Status];
  /** Something other than the passing of time changed. */
  change: [];
  library: [];
};

/** A live connection to the app that repairs itself, and the last known state behind it. */
export class Deck extends EventEmitter<Events> {
  status: Status = "unpaired";
  state: State | null = null;
  private pairing: Pairing | null = null;
  private socket: WebSocket | null = null;
  private route = 0;
  private refusals = 0;
  private tries = 0;
  private timer: NodeJS.Timeout | undefined;
  private silence: NodeJS.Timeout | undefined;
  private playingSince = 0;
  private sounds = new Map<string, Sound>();

  pair(pairing: Pairing | null): void {
    this.hangUp();
    this.pairing = pairing;
    this.state = null;
    this.route = this.tries = this.refusals = 0;
    if (pairing) this.connect();
    else this.become("unpaired");
  }

  send(command: Command): boolean {
    if (this.status !== "connected" || !this.socket) return false;
    this.socket.send(JSON.stringify(command));
    return true;
  }

  /** Slower than `send`, but tells whether the app accepted it. */
  async ask(name: string, body: object): Promise<boolean> {
    if (this.status !== "connected" || !this.pairing) return false;
    try {
      const answer = await fetch(`http://${this.address}/api/${name}`, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-Yapdeck-Key": this.pairing.key },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(3000),
      });
      return answer.ok;
    } catch {
      return false;
    }
  }

  sound(id: string | undefined): Sound | undefined {
    return id === undefined ? undefined : this.sounds.get(id);
  }

  /** The latest playback of a sound, with its position as of now. */
  playback(sound: string): Playing | undefined {
    const found = this.state?.playing.findLast((playing) => playing.sound === sound);
    return found && { ...found, position: this.positionOf(found) };
  }

  private positionOf({ position, duration, paused, looping }: Playing): number {
    const now = position + (paused ? 0 : (performance.now() - this.playingSince) / 1000);
    return looping ? now % Math.max(0.05, duration) : Math.min(now, duration);
  }

  private get address(): string {
    const addresses = this.pairing ? addressesOf(this.pairing) : [];
    return addresses[this.route % addresses.length];
  }

  private become(status: Status): void {
    if (this.status === status) return;
    this.status = status;
    this.emit("status", status);
    this.emit("change");
  }

  private hangUp(): void {
    clearTimeout(this.timer);
    clearTimeout(this.silence);
    const socket = this.socket;
    this.socket = null;
    if (!socket) return;
    socket.removeAllListeners();
    // Closing before the connection is made reports an error nobody waits for.
    socket.on("error", () => {});
    socket.terminate();
  }

  private connect(): void {
    this.hangUp();
    const { pairing } = this;
    if (!pairing) return;
    if (this.status !== "offline") this.become("connecting");
    const socket = new WebSocket(`ws://${this.address}/api/live`, { handshakeTimeout: PATIENCE });
    this.socket = socket;
    const stayPatient = () => {
      clearTimeout(this.silence);
      this.silence = setTimeout(() => socket.terminate(), this.status === "connected" ? SILENCE : PATIENCE);
    };
    socket.on("open", () => {
      stayPatient();
      socket.send(JSON.stringify({ type: "auth", key: pairing.key }));
    });
    socket.on("ping", stayPatient);
    socket.on("message", (data) => {
      this.receive(JSON.parse(String(data)));
      stayPatient();
    });
    // A close always follows.
    socket.on("error", () => {});
    socket.on("close", (code) => this.lost(code));
  }

  private lost(code: number): void {
    const wasConnected = this.status === "connected";
    this.hangUp();
    if (this.state) this.state = { ...this.state, playing: [] };
    const routes = this.pairing ? addressesOf(this.pairing).length : 1;
    if (code === BAD_KEY) this.refusals++;
    if (wasConnected && code === BAD_KEY) this.refusals = routes;
    if (this.refusals >= routes) return this.become("badKey");
    if (!wasConnected) this.route++;
    // The second address is tried at once; only a full round without an answer means offline.
    if (!wasConnected && this.route % routes !== 0) return this.connect();
    this.refusals = 0;
    this.become("offline");
    this.timer = setTimeout(() => this.connect(), RETRIES[Math.min(this.tries++, RETRIES.length - 1)]);
  }

  /** Stays with the address that worked, or every reconnection would wait for the other one to time out. */
  private settle(): void {
    const { address, pairing } = this;
    this.route = 0;
    if (!pairing || pairing.address === address) return;
    this.pairing = { ...pairing, address };
    this.emit("moved", this.pairing);
  }

  private receive(message: { type: string } & Partial<State>): void {
    const { type, ...fields } = message;
    if (type === "state") {
      this.state = fields as State;
      this.tries = this.refusals = 0;
    } else if (this.state && ["library", "voices", "voice", "volume", "playing", "look"].includes(type)) {
      this.state = { ...this.state, ...fields };
    } else {
      return;
    }
    if (fields.playing) this.playingSince = performance.now();
    if (fields.sounds) this.sounds = new Map(fields.sounds.map((sound) => [sound.id, sound]));
    if (type === "state") {
      this.settle();
      this.become("connected");
    }
    if (["state", "library", "voices"].includes(type)) this.emit("library");
    this.emit("change");
  }
}

/** The one connection all keys share. */
export const deck = new Deck();
