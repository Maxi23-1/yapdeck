// The queue's part of the stand-in for the Rust side. `?queue=500` fills it, `?playlists` adds some.

import type { Commands, Events, Playlist, QueueState, Sound } from "./api";

interface Player {
  sounds: () => Sound[];
  start: (sound: Sound) => number;
  stop: (id: number) => void;
  pause: (id: number, paused: boolean) => void;
  position: (id: number) => number;
  emit: <K extends keyof Events>(event: K, payload: Events[K]) => void;
}

type Table = { [K in keyof Commands]?: (args: Commands[K][0]) => unknown };

export function queueTable(player: Player) {
  const params = new URLSearchParams(location.search);
  let nextId = 1;
  let undo: QueueState | null = null;
  const entry = (sound: string) => ({ id: nextId++, sound, failed: false });
  const pick = (at: number) => `s${(at * 5 + 2) % Math.min(24, Number(params.get("sounds") ?? 24))}`;
  let state: QueueState = {
    entries: Array.from({ length: Number(params.get("queue") ?? 0) }, (_, at) => entry(pick(at))),
    at: 0, status: "stopped", playing: null, shuffle: false, repeat: "off", between: 0,
  };
  let playlists: Playlist[] = params.has("playlists")
    ? [
        { id: "party", name: "Party", color: 1, emoji: "🎉", sounds: ["s14", "s20", "s0", "s18", "s15", "s0"] },
        { id: "boss", name: "Boss fight", color: 8, emoji: "👻", sounds: ["s11", "s4", "s18", "s21"] },
        { id: "calm", name: "Waiting room", color: 5, emoji: null, sounds: ["s14", "s20"] },
      ]
    : [];

  const say = () => player.emit("queue", (state = { ...state }));
  const tell = () => player.emit("playlists", (playlists = [...playlists]));
  const live = () => state.status !== "stopped";
  const from = () => Math.min(state.entries.length, state.at + (live() ? 1 : 0));

  function halt() {
    if (state.playing !== null) player.stop(state.playing);
    Object.assign(state, { playing: null, status: "stopped" });
  }
  function begin() {
    halt();
    if (state.at >= state.entries.length) state.at = 0;
    const sound = player.sounds().find((item) => item.id === state.entries[state.at]?.sound);
    if (!sound) return say();
    Object.assign(state, { status: "playing", playing: player.start(sound) });
    say();
  }
  function goOn(byHand: boolean) {
    halt();
    if (!(state.repeat === "one" && !byHand)) state.at++;
    if (state.at < state.entries.length) return begin();
    if (state.repeat !== "off") return begin();
    say();
  }
  function pause(paused: boolean) {
    if (state.playing === null) return paused ? undefined : begin();
    player.pause(state.playing, paused);
    state.status = paused ? "paused" : "playing";
    say();
  }
  const remember = () => (undo = structuredClone(state));
  const mix = <T>(items: T[]) => items.map((item) => ({ item, key: Math.random() })).sort((a, b) => a.key - b.key).map(({ item }) => item);

  function replace(sounds: string[], first: number | null, shuffle: boolean | null) {
    remember();
    halt();
    state.shuffle = shuffle ?? state.shuffle;
    const all = sounds.map(entry);
    const start = all[first ?? 0];
    state.entries = state.shuffle ? (first === null ? mix(all) : [start, ...mix(all.filter((item) => item !== start))]) : all;
    state.at = state.shuffle ? 0 : (first ?? 0);
    begin();
  }

  const table: Table = {
    queue_add: ({ sounds, next }) => {
      const fresh = sounds.map(entry);
      const at = next ? from() : state.entries.length;
      state.entries = [...state.entries.slice(0, at), ...fresh, ...state.entries.slice(at)];
      say();
      return fresh.map((item) => item.id);
    },
    queue_play: ({ entry }) => {
      if (entry === null && state.playing !== null) return pause(false);
      if (entry !== null) state.at = state.entries.findIndex((item) => item.id === entry);
      begin();
    },
    queue_replace: ({ sounds, first, shuffle }) => replace(sounds, first, shuffle),
    queue_pause: ({ paused }) => pause(paused),
    queue_next: () => (live() ? goOn(true) : begin()),
    queue_previous: () => {
      if (state.playing === null || player.position(state.playing) < 3) state.at = Math.max(0, state.at - 1);
      begin();
    },
    queue_move: ({ entries, before }) => {
      const rest = state.entries.filter((item) => !entries.includes(item.id));
      const at = before === null ? rest.length : rest.findIndex((item) => item.id === before);
      if (at < 0) return;
      rest.splice(at, 0, ...entries.map((id) => state.entries.find((item) => item.id === id)!));
      state.entries = rest;
      say();
    },
    queue_remove: ({ entries }) => {
      remember();
      state.at -= state.entries.slice(0, state.at).filter((item) => entries.includes(item.id)).length;
      state.entries = state.entries.filter((item) => !entries.includes(item.id));
      say();
    },
    queue_clear: () => {
      remember();
      state.entries = live() ? [state.entries[state.at]] : [];
      state.at = 0;
      say();
    },
    queue_undo: () => {
      if (!undo) return;
      const playing = live() ? state.entries[state.at]?.id : null;
      const there = undo.entries.findIndex((item) => item.id === playing);
      if (there < 0) halt();
      Object.assign(state, { entries: undo.entries, at: there < 0 ? undo.at : there });
      undo = null;
      say();
    },
    queue_options: ({ options }) => {
      if (options.shuffle !== undefined && options.shuffle !== state.shuffle) {
        const coming = state.entries.slice(from());
        state.entries = [...state.entries.slice(0, from()), ...(options.shuffle ? mix(coming) : coming.sort((a, b) => a.id - b.id))];
      }
      Object.assign(state, options);
      say();
    },
    create_playlist: ({ name, color, emoji, sounds }) => {
      const made = { id: `list${nextId++}`, name, color, emoji, sounds };
      playlists.push(made);
      tell();
      return made;
    },
    update_playlist: ({ id, patch }) => {
      playlists = playlists.map((item) => (item.id === id ? { ...item, ...patch } : item));
      tell();
    },
    delete_playlist: ({ id }) => {
      playlists = playlists.filter((item) => item.id !== id);
      tell();
    },
    restore_playlist: ({ playlist, at }) => {
      playlists.splice(at, 0, playlist);
      tell();
    },
    reorder_playlists: ({ ids }) => {
      playlists.sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
      tell();
    },
    play_playlist: ({ id, first, shuffle }) => replace(playlists.find((item) => item.id === id)!.sounds, first, shuffle),
  };

  return {
    table,
    boot: () => ({ playlists, queue: state }),
    /** A sound of the queue played to its end. */
    ended: (id: number) => {
      if (id !== state.playing) return;
      state.playing = null;
      setTimeout(() => goOn(false));
    },
    stopped: (id: number | null) => {
      if (!live() || (id !== null && id !== state.playing)) return;
      halt();
      say();
    },
    /** True if it was the queue's. */
    paused: (id: number, paused: boolean) => {
      if (id !== state.playing) return false;
      pause(paused);
      return true;
    },
  };
}
