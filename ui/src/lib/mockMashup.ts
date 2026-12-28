// Stands in for the part that makes mashups. It takes its time, goes on while nobody looks and even
// while the page is loaded again, and its first guesses are wrong. `slow` and `fail` in the address
// make it slow and make it fail.

import type { DjSong, DjState, Mashup, MashupTurn, MashupPlace, MashupState, MashupStep, Wish } from "../dj/api";
import type { Commands, Events } from "./api";

const params = new URLSearchParams(location.search);
type Emit = <K extends keyof Events>(event: K, payload: Events[K]) => void;
type Table = { [K in keyof Commands]?: (args: Commands[K][0]) => unknown };

const KEPT = "mock.mashup";
/** Each step and its part of the whole. */
const STEPS: [MashupStep, number][] = [["listen", 0.1], ["split", 0.55], ["study", 0.05], ["plan", 0.08], ["render", 0.22]];
const TAKES = params.has("slow") ? 75 : 5;

interface Job {
  songs: string[];
  wish: Wish;
  place: MashupPlace;
  since: number;
}

/** Two, three or four songs that take turns, the way the preset wants it. */
function mashupOf({ songs, wish, place }: Job): Mashup {
  const count = songs.length;
  const lead = wish.lead ?? wish.seed % count;
  const sings = (at: number) => {
    if (wish.voices === "none") return [];
    const who = Array.from({ length: count }, (_, step) => (lead + at + step) % count).filter((song) => !wish.muted.includes(song));
    if (wish.voices === "one" || wish.preset === "vocal") return who.includes(lead) ? [lead] : who.slice(0, 1);
    return who.slice(0, 1);
  };
  const plays = (at: number) => (lead + 1 + at) % count;
  const drums = (at: number) => wish.beat ?? plays(at);
  const long: [Mashup["parts"][number]["kind"], number, number[], number | null, number | null][] = [
    ["intro", 15, [], plays(0), null], ["tease", 8, sings(0), null, null], ["verse", 30, sings(0), plays(0), drums(0)], ["build", 15, sings(0), plays(0), drums(1)], ["drop", 30, sings(0), plays(1), drums(1)],
    ["break", 15, sings(1), plays(1), null], ["verse", 30, sings(1), plays(1), drums(1)], ["build", 15, sings(1), plays(2), drums(2)], ["drop", 30, sings(2), plays(2), drums(2)], ["final", 30, sings(3), plays(0), drums(0)], ["outro", 15, [], plays(0), null],
  ];
  const plan = wish.preset === "short" ? long.slice(1, 5) : long;
  const stretch = wish.seconds ? wish.seconds / plan.reduce((sum, part) => sum + part[1], 0) : 1;
  let from = 0;
  const parts = plan.map(([kind, length, voices, , drums], at) => {
    const [begin, count] = [from, wish.weave === "parts" || wish.preset === "medley" ? 1 : Math.max(1, Math.round(length / 7.5))];
    from += length * stretch;
    const turns = Array.from({ length: count }, (_, turn): MashupTurn => {
      const voice = voices.length ? (sings(at + turn)[0] ?? null) : null;
      const music = turn % 3 === 2 && voice !== null ? voice : ((voice ?? at) + 1) % songs.length;
      const step = (length * stretch) / count;
      return { from: begin + turn * step, to: begin + (turn + 1) * step, voice, music, bass: drums === null ? null : music, drums };
    });
    return { kind, from: begin, to: from, turns };
  });
  return { id: `mash${wish.seed}`, place, songs, duration: from, bpm: 126, verdict: 0.86, notes: ["tempoClose", "keysTuned", "bothSing"], parts, wish };
}

export function mashupTable(emit: Emit, desk: DjState, songs: () => DjSong[], add: (song: DjSong) => void): Table {
  let job: Job | null = JSON.parse(sessionStorage.getItem(KEPT) ?? "null");
  let made: Mashup | null = null;
  let failed: string | null = null;
  let timer: ReturnType<typeof setInterval> | undefined;

  const age = (job: Job) => (Date.now() - job.since) / 1000 / TAKES;
  const settle = () => {
    if (!job || age(job) < 1) return;
    if (params.has("fail")) failed = "nothingFits";
    else {
      stop();
      made = mashupOf(job);
    }
    keep(null);
  };
  const keep = (next: Job | null) => {
    job = next;
    if (next) sessionStorage.setItem(KEPT, JSON.stringify(next));
    else sessionStorage.removeItem(KEPT);
    clearInterval(timer);
    if (next) timer = setInterval(report, 400);
  };
  const state = (): MashupState => {
    settle();
    if (!job) return { making: null, made, failed };
    let rest = age(job);
    const at = STEPS.findIndex(([, part]) => (rest < part ? true : ((rest -= part), false)));
    const [step] = STEPS[Math.max(0, at)];
    // Nobody can know it exactly.
    const guess = (1 - age(job)) * TAKES * (1 + 0.5 * Math.sin(Date.now() / 900) * (1 - age(job)));
    return { making: { place: job.place, songs: job.songs, wish: job.wish, step, progress: age(job), left: age(job) < 0.04 ? null : guess }, made, failed: null };
  };
  const report = () => emit("djMashup", state());
  const stop = () => void (desk.mashup = null);
  if (job) keep(job);

  return {
    dj_mashup: ({ songs, wish, place = "dj" }) => {
      failed = null;
      keep({ songs, wish, place, since: Date.now() });
      report();
    },
    dj_cancel_mashup: () => {
      keep(null);
      report();
    },
    dj_mashup_state: state,
    dj_mashup_time: ({ songs: ids, split, wish }) => 10 + (wish.seconds ?? 170) / 15 + ids.filter((id) => split && !songs().find((song) => song.id === id)?.split).length * 45,
    dj_forget_mashup: () => {
      stop();
      made = failed = null;
      keep(null);
      report();
    },
    dj_play_mashup: ({ at }) => {
      for (const deck of desk.decks) deck.playing = false;
      desk.mashup = { at, playing: true };
    },
    dj_pause_mashup: ({ paused }) => {
      if (desk.mashup) desk.mashup.playing = !paused;
    },
    dj_stop_mashup: stop,
    dj_draft_mashup: ({ title }) => ({ id: "draft", title, duration: made?.duration ?? 60, bars: [], source: null }),
    dj_keep_mashup: ({ title }) => {
      const song: DjSong = { ...songs()[0], id: `song${songs().length % 14}x`, title, artist: null, duration: made!.duration, added: Date.now(), split: false };
      add(song);
      return song;
    },
  };
}
