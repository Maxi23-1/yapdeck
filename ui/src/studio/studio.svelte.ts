// The open project: what is selected, every change with its undo, and playback. The window owns the
// project and sends it whole after each change; the Rust side plays and saves it.

import type { AddMedia, AppError, Beats, Clip, Events, Id, Media, Project, Sound, Tempo, Tool, Track } from "../lib/api";
import { call, listen } from "../lib/bridge";
import { copyEffects, PLAIN, pasted, type Copied } from "../lib/copied.svelte";
import { t, tn, type Key } from "../lib/i18n.svelte";
import { PALETTE } from "../lib/palette";
import { STUDIO, app, attempt, describe, needStrongFilter, toast } from "../lib/state.svelte";
import * as edit from "./edit";
import { pulse } from "./beats.svelte";
import { Listener, type Overheard } from "./overheard";
import { BAR, beatOf, firstBar, firstBeatIn, fitting, nearestLine } from "./tempo";
import { tiles } from "./tiles";
import { View } from "./view.svelte";
import { waves } from "./waves.svelte";

export interface Range {
  from: number;
  to: number;
  tracks: Set<Id>;
}

/** Something on its way from the side panel to the timeline. */
export interface Carried {
  title: string;
  color: string;
  duration: number | null;
  x: number;
  y: number;
}

/** Everything a volume, speed, effect or fade is changed on. */
export type Scope = "clips" | "track" | "all";

export type Panel = "sounds" | "adjust" | "dj";

/** What the adjustments of a clip are made of. */
export type Shape = Pick<Clip, "speed" | "pitch" | "reverse" | "effects">;

const MOST_STEPS = 300;
/** Seconds. No microphone takes longer to open. */
const SLOW_MIC = 1.5;
/** Seconds that sound takes to the ear and back from the microphone, as measured. */
const THERE_AND_BACK = 0.08;
/** Seconds in which a sound goes silent when it is stopped. */
const FADE = 0.12;

/** Remembers whether the side panel is open. */
const PANEL = "studio.panel";

/** Where something new goes, and how. Without a moment it goes to the line, without a track to one with room. */
interface Place {
  at?: number | null;
  /** `null` stands for a new one. */
  track?: Id | null;
  /** In place of the selected stretch, if there is one. */
  paste?: boolean;
  color?: number;
  /** What is different from a whole piece. */
  shape?: Partial<Clip>;
}

class Studio {
  project = $state.raw<Project | null>(null);
  loaded = $state(false);
  /** Selected clips. Never at the same time as a range. */
  clips = $state.raw<Set<Id>>(new Set());
  range = $state.raw<Range | null>(null);
  /** The clips were chosen by hand, and not by what was done last. Then only they are played. */
  picked = $state(false);
  /** The track in use, where things are pasted. */
  track = $state<Id | null>(null);
  /** Seconds. Where playing starts and pasting goes. */
  cursor = $state(0);
  looping = $state(false);
  toOthers = $state(false);
  /** The line that is shown over every clip, and the one that was shown last. */
  line = $state<edit.LineName | null>(null);
  #lastLine: edit.LineName = "points";
  /** Shows beats and bars, and pulls things towards them. */
  grid = $state(true);
  panel = $state<Panel>("sounds");
  panelOpen = $state(localStorage.getItem(PANEL) !== "closed");
  scope = $state<Scope>("clips");
  /** What is being worked on, to say so. */
  busy = $state<Key | null>(null);
  /** The recording that a tool works on. */
  working = $state<Id | null>(null);
  /** Recordings that are still being added. */
  adding = $state(0);
  carried = $state.raw<Carried | null>(null);
  /** What the pointer is over, for the hint. */
  pointed = $state<"wave" | "name" | null>(null);
  recording = $state.raw<{ at: number; since: number } | null>(null);
  /** Notes which sounds are played meanwhile. */
  #listener = new Listener();
  #deafen: (() => void) | null = null;
  /** Seconds that have been recorded, for showing them. */
  recorded = $state(0);
  /** Where playing was when it was heard of last. */
  report = { position: 0, at: 0 };

  readonly view = new View(() => this.length);

  #past = $state.raw<Project[]>([]);
  #future = $state.raw<Project[]>([]);
  /** Before the drag or slider that is still going on. */
  #before: Project | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #sent: Promise<unknown> = Promise.resolve();
  #unsent = false;
  #held: { project: Id; tracks: Track[]; length: number } | null = null;
  #copying: Promise<unknown> = Promise.resolve();
  /** What is played: up to the end if it has none, and around and around if it is looped. */
  #round = $state.raw<{ from: number; to: number | null; looped: boolean }>({ from: 0, to: null, looped: false });
  /**
   * How the line got to where it is. Only a line that somebody put there, or that was paused there,
   * is where playing starts. One that a new sound pushed along is not.
   */
  #line: "left" | "put" | "paused" = "left";
  /** Where to go back to when playing ends by itself. */
  #home: { at: number; line: "left" | "put" } | null = null;
  /** Where the last playing began. */
  #from = 0;
  /** It plays to the end of everything, and only for whoever sits here. */
  #plain = false;
  /** How long recordings turned out to be, in seconds. */
  #lengths = new Map<Id, number>();
  #unlisten: (() => void) | null = null;

  tracks = $derived(this.project?.tracks ?? []);
  length = $derived(edit.lengthOf(this.tracks));
  empty = $derived(this.tracks.every((track) => !track.clips.length));
  canUndo = $derived(this.#past.length > 0);
  canRedo = $derived(this.#future.length > 0);
  playing = $derived.by(() => {
    const item = app.playing.find((item) => item.sound === STUDIO);
    // Until the first report comes in, the position is zero wherever it began.
    if (!item) return null;
    const clock = item.position || this.#from;
    return { ...item, clock, position: this.lineAt(clock) };
  });
  tempo = $derived(this.project?.tempo ?? null);
  /** The library sound that saving changes. */
  sound = $derived(this.project?.sound ? (app.byId.get(this.project.sound) ?? null) : null);
  media = $derived(new Map(this.project?.media.map((media) => [media.id, media])));
  /** Selected clips, or those that the range touches. */
  chosen = $derived.by(() => {
    const { range, clips } = this;
    return this.tracks.flatMap((track) =>
      track.clips.filter((clip) => (range ? range.tracks.has(track.id) && clip.start < range.to - 1e-4 && edit.endOf(clip) > range.from + 1e-4 : clips.has(clip.id))),
    );
  });
  /** The last moment that has something to hear. */
  end = $derived(edit.lengthOf(edit.heard(this.tracks)) || this.length);
  /** What playing keeps to: the chosen stretch, or from the first chosen clip to the last. */
  part = $derived.by(() => {
    const { range, chosen } = this;
    if (range) return { from: range.from, to: range.to };
    if (!this.picked || !chosen.length) return null;
    const [from, to] = [Math.min(...chosen.map((clip) => clip.start)), Math.max(...chosen.map(edit.endOf))];
    return from <= 0.001 && to >= this.end - 0.001 ? null : { from, to };
  });
  current = $derived(this.tracks.find((track) => track.id === this.track) ?? this.tracks[0] ?? null);

  // Opening

  /** For when the page opens: with a sound of the library, or with what was there before. */
  async load(sound: Id | null) {
    this.#unlisten ??= await listen("media", (news) => this.#hear(news));
    if (sound) await this.start(sound);
    else if (!this.loaded) {
      const project = await attempt(call("studio_current"));
      if (!this.project) this.#enter(project ?? null);
      this.loaded = true;
    }
  }

  /** Recordings can be worked with while they are still being decoded. */
  #hear({ name, state, duration }: Events["media"]) {
    if (state !== "failed") waves.arrived(name, state === "ready");
    if (state === "ready") {
      this.#lengths.set(name, duration);
      this.#correct(name, duration);
    } else if (state === "failed" && this.media.has(name)) {
      toast(t("error.unsupported"), { tone: "bad" });
      this.setTracks(this.tracks.map((track) => (track.clips.some((clip) => clip.media === name) ? { ...track, clips: track.clips.filter((clip) => clip.media !== name) } : track)));
    }
  }

  /** The file did not tell the exact length. This is no change of the user, so no step of undo has the old one. */
  #correct(id: Id, duration: number) {
    const known = this.media.get(id)?.duration;
    if (known === undefined || Math.abs(known - duration) < 1e-4) return;
    const right = (project: Project): Project => ({
      ...project,
      media: project.media.map((media) => (media.id === id ? { ...media, duration } : media)),
      tracks: project.tracks.map((track) =>
        track.clips.some((clip) => clip.media === id) ? { ...track, clips: track.clips.map((clip) => (clip.media === id ? edit.remeasure(clip, known, duration) : clip)) } : track,
      ),
    });
    this.#past = this.#past.map(right);
    this.#future = this.#future.map(right);
    this.#before &&= right(this.#before);
    this.project = right(this.project!);
    this.send();
  }

  /** Opens another project, or none, once `work` has it. */
  async #switch(work: () => Promise<Project>) {
    await this.flush();
    const project = await attempt(work());
    if (project) this.#enter(project);
    this.loaded = true;
    return !!project;
  }

  #enter(project: Project | null) {
    this.forgetPictures();
    this.project = project;
    this.#past = this.#future = [];
    this.#before = null;
    this.clips = new Set();
    this.range = null;
    this.track = project?.tracks[0]?.id ?? null;
    this.cursor = 0;
    this.picked = false;
    this.#line = "left";
    this.#home = null;
    this.panel = project?.tracks.length ? this.panel : "sounds";
    this.view.fit();
  }

  /** Pictures of the sounds are only of use while they are on screen. */
  forgetPictures() {
    waves.forget();
    tiles.forget();
    pulse.forget();
  }

  /** Opens the side panel, or closes it. */
  showPanel(panel: Panel | null) {
    if (panel) this.panel = panel;
    this.panelOpen = !!panel;
    localStorage.setItem(PANEL, panel ? "open" : "closed");
  }

  /** Shows a line over the clips, or none. */
  showLine(line: edit.LineName | null = this.line ? null : this.#lastLine) {
    this.line = line;
    if (line) this.#lastLine = line;
  }

  start = (sound: Id | null = null) => this.#switch(() => call("studio_new", { sound }));
  open = (id: Id) => this.#switch(() => call("studio_open", { id }));
  /** A project that something else made, and that is open on the other side by then. */
  adopt = (work: () => Promise<Project>) => this.#switch(work);

  async remove(id: Id) {
    const open = this.project?.id === id;
    if (!(await attempt(call("studio_delete", { id }).then(() => true)))) return;
    if (open) this.#enter(null);
  }

  // Changes

  /** One step that can be undone. */
  commit(project: Project) {
    const before = this.#before ?? this.project;
    this.#before = null;
    if (!before) return;
    if (project !== before) {
      this.#past = [...this.#past.slice(-MOST_STEPS), before];
      this.#future = [];
    }
    this.#take(project);
    this.send();
    this.#goAlong();
  }

  setTracks(tracks: Track[]) {
    if (this.project) this.commit({ ...this.project, tracks });
  }

  /** Shown while something is still being dragged. `heard` for what can change while it plays. */
  preview(project: Project, heard = false) {
    this.#before ??= this.project;
    this.#take(project);
    if (heard) this.send();
  }

  /** Ends what `preview` began: as one step, or not at all. */
  settle(keep = true) {
    if (!this.#before) return;
    if (keep) this.commit(this.project!);
    else {
      this.#take(this.#before);
      this.#before = null;
      this.send();
    }
  }

  /** What the project was before the drag that is going on. */
  get base(): Project {
    return this.#before ?? this.project!;
  }

  #take(project: Project) {
    this.project = project;
    const ids = new Set(project.tracks.flatMap((track) => track.clips.map((clip) => clip.id)));
    if ([...this.clips].some((id) => !ids.has(id))) this.clips = new Set([...this.clips].filter((id) => ids.has(id)));
    if (!project.tracks.some((track) => track.id === this.track)) this.track = project.tracks[0]?.id ?? null;
  }

  #step(from: Project[], project: Project): [Project[], Project] | null {
    const next = from.at(-1);
    // Recordings that were added since stay known, so that every step has what it needs.
    return next ? [from.slice(0, -1), { ...next, media: project.media, sound: project.sound }] : null;
  }

  undo() {
    this.settle();
    const step = this.project && this.#step(this.#past, this.project);
    if (!step) return;
    this.#future = [...this.#future, this.project!];
    this.#past = step[0];
    this.#take(step[1]);
    this.range = null;
    this.send();
    this.#goAlong();
  }

  redo() {
    const step = this.project && this.#step(this.#future, this.project);
    if (!step) return;
    this.#past = [...this.#past, this.project!];
    this.#future = step[0];
    this.#take(step[1]);
    this.range = null;
    this.send();
    this.#goAlong();
  }

  /** Soon, so that a slider does not send a hundred of them. */
  send() {
    this.#unsent = true;
    this.#timer ??= setTimeout(() => this.flush(), 60);
  }

  /** At once, for whoever is about to use the project on the other side. */
  flush(): Promise<unknown> {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    if (this.#unsent && this.project) {
      this.#unsent = false;
      const project = this.project;
      this.#sent = this.#sent.then(() => attempt(call("studio_set", { project })));
    }
    return this.#sent;
  }

  /** Another version of the last step, in its place. */
  exchange(project: Project) {
    this.settle();
    this.#future = [];
    this.#take(project);
    this.range = null;
    this.send();
  }

  // Selecting

  /** Chooses clips by hand. */
  pick(ids: Iterable<Id>) {
    this.select(ids);
    this.picked = this.clips.size > 0;
    if (!this.playing) this.#line = "left";
  }

  /** Chooses the clips that something was just done with. */
  select(ids: Iterable<Id>) {
    this.range = null;
    this.picked = false;
    this.clips = new Set(ids);
    if (this.clips.size) this.scope = "clips";
    const track = this.tracks.find((track) => track.clips.some((clip) => this.clips.has(clip.id)));
    if (track) this.track = track.id;
  }

  setRange(range: Range | null) {
    this.clips = new Set();
    this.picked = false;
    this.range = range && range.to - range.from >= edit.LEAST ? range : null;
    if (this.range) this.scope = "clips";
  }

  selectAll() {
    this.pick(this.tracks.flatMap((track) => track.clips.map((clip) => clip.id)));
  }

  /**
   * The clips that a change is meant for. A selected stretch is cut free first, so that only it
   * changes.
   */
  #free(tracks: Track[]): { tracks: Track[]; ids: Set<Id> } {
    const { range } = this;
    if (!range) return { tracks, ids: new Set(this.clips) };
    const ids = new Set<Id>();
    const next = tracks.map((track) => {
      if (!range.tracks.has(track.id)) return track;
      const { inside, outside } = edit.divide(track.clips, range.from, range.to);
      inside.forEach((clip) => ids.add(clip.id));
      return inside.length ? { ...track, clips: [...outside, ...inside] } : track;
    });
    return { tracks: next, ids };
  }

  /** Changes the chosen clips. While a slider moves, `done` is false. */
  change(change: (clip: Clip) => Clip, done = true) {
    if (!this.project) return;
    const { tracks, ids } = this.#free(this.project.tracks);
    if (!ids.size) return;
    const project = { ...this.project, tracks: edit.mapClips(tracks, ids, change) };
    if (this.range) this.select(ids);
    done ? this.commit(project) : this.preview(project, true);
  }

  /** Another speed, tone, direction or set of effects. */
  reshape(shape: Partial<Shape>, done = true) {
    if (!this.project) return;
    const free = this.#free(this.project.tracks);
    if (!free.ids.size) return;
    let tracks = free.tracks;
    const { speed, ...rest } = shape;
    if (speed !== undefined) tracks = tracks.map((track) => (track.clips.some((clip) => free.ids.has(clip.id)) ? edit.withSpeed(track, free.ids, () => speed) : track));
    tracks = edit.mapClips(tracks, free.ids, (clip) => ({ ...clip, ...rest }));
    if (this.range) this.select(free.ids);
    const project = { ...this.project, tracks };
    // Another speed or tone has to be made first, so it is not worth sending while it still changes.
    done ? this.commit(project) : this.preview(project, speed === undefined && shape.pitch === undefined);
  }

  /** Puts copied effects on what is chosen. A single one joins those that each piece has. */
  pasteEffects(held: Copied) {
    if (!held.single) return this.reshape(pasted(PLAIN, held));
    this.change((clip) => ({ ...clip, effects: pasted(clip, held).effects }));
  }

  /** The effects of the first piece that is chosen. */
  copyEffects() {
    const clip = this.chosen[0];
    if (clip) copyEffects(clip);
  }

  patchTrack(id: Id, patch: Partial<Track>, done = true) {
    if (!this.project) return;
    const project = { ...this.project, tracks: this.project.tracks.map((track) => (track.id === id ? { ...track, ...patch } : track)) };
    done ? this.commit(project) : this.preview(project, true);
  }

  patchProject(patch: Partial<Pick<Project, "name" | "volume" | "effects">>, done = true) {
    if (!this.project) return;
    const project = { ...this.project, ...patch };
    done ? this.commit(project) : this.preview(project, true);
  }

  /** A colour that none of the others has, as long as there is one. */
  freeColor = (used: number[]): number =>
    [9, 6, 2, 4, 1, 8, 5, 0, 7, 3, 10, 11].find((color) => !used.includes(color)) ?? used.length % PALETTE.length;

  makeTrack = (): Track => edit.newTrack(this.freeColor(this.tracks.map((track) => track.color)));

  addTrack() {
    const track = this.makeTrack();
    this.setTracks([...this.tracks, track]);
    this.track = track.id;
  }

  removeTrack(id: Id) {
    this.range = null;
    this.setTracks(this.tracks.filter((track) => track.id !== id));
  }

  duplicateTrack(id: Id) {
    const at = this.tracks.findIndex((track) => track.id === id);
    if (at < 0) return;
    const { color } = this.makeTrack();
    const copy = { ...this.tracks[at], id: edit.newId(), color, clips: this.tracks[at].clips.map((clip) => ({ ...clip, id: edit.newId() })) };
    this.setTracks(this.tracks.toSpliced(at + 1, 0, copy));
    this.track = copy.id;
  }

  moveTrack(id: Id, by: number) {
    const at = this.tracks.findIndex((track) => track.id === id);
    const to = at + by;
    if (at < 0 || to < 0 || to >= this.tracks.length) return;
    this.setTracks(this.tracks.toSpliced(at, 1).toSpliced(to, 0, this.tracks[at]));
  }

  // Cutting

  split() {
    if (!this.project) return;
    const { range } = this;
    const only = range?.tracks ?? (this.clips.size ? null : new Set(this.tracks.map((track) => track.id)));
    const at = edit.whole(this.here);
    const moments = range ? [range.from, range.to] : [at];
    const tracks = this.tracks.map((track) => {
      if (only ? !only.has(track.id) : !track.clips.some((clip) => this.clips.has(clip.id))) return track;
      const clips = moments.reduce((clips, at) => edit.splitAt(clips, at), track.clips);
      return clips.length === track.clips.length ? track : { ...track, clips };
    });
    if (tracks.every((track, at) => track === this.tracks[at])) return;
    this.setTracks(tracks);
    // The part after the cut, ready to be moved or deleted.
    if (!range) this.select(tracks.flatMap((track) => track.clips.filter((clip) => Math.abs(clip.start - at) < 1e-4 && (!only || only.has(track.id)))).map((clip) => clip.id));
  }

  /** `close` pulls the rest together after a stretch was taken out. */
  delete(close = !!this.range) {
    if (!this.project) return;
    const { range, clips } = this;
    if (range) {
      const tracks = this.tracks.map((track) => (range.tracks.has(track.id) ? { ...track, clips: edit.cutOut(track.clips, range.from, range.to, close) } : track));
      this.range = null;
      this.setTracks(tracks);
      this.go(range.from);
    } else if (clips.size) {
      const tracks = this.tracks.map((track) => {
        if (!track.clips.some((clip) => clips.has(clip.id))) return track;
        if (!close) return { ...track, clips: track.clips.filter((clip) => !clips.has(clip.id)) };
        const gone = track.clips.filter((clip) => clips.has(clip.id)).sort((a, b) => b.start - a.start);
        return { ...track, clips: gone.reduce((rest, clip) => edit.cutOut(rest, clip.start, edit.endOf(clip), true), track.clips) };
      });
      this.setTracks(tracks);
    }
  }

  /** Leaves only the chosen stretch. */
  keepOnly() {
    const { range } = this;
    if (!this.project || (!range && !this.clips.size)) return;
    const { tracks, ids } = this.#free(this.tracks);
    const kept = tracks.map((track) => (range && !range.tracks.has(track.id) ? track : { ...track, clips: track.clips.filter((clip) => ids.has(clip.id)) }));
    const first = Math.min(...kept.flatMap((track) => track.clips.filter((clip) => ids.has(clip.id)).map((clip) => clip.start)));
    if (!Number.isFinite(first)) return;
    this.setTracks(kept.map((track) => (range && !range.tracks.has(track.id) ? track : { ...track, clips: edit.shift(track.clips, -first) })));
    this.select(ids);
    this.go(0);
    this.view.fit(true);
  }

  silence() {
    this.delete(false);
  }

  joinPieces() {
    const ids = new Set(this.chosen.map((clip) => clip.id));
    this.setTracks(this.tracks.map((track) => (track.clips.some((clip) => ids.has(clip.id)) ? { ...track, clips: edit.join(track.clips, ids) } : track)));
  }

  // Copying

  /** The chosen pieces, each on its track. */
  #pieces(): Track[] {
    const { tracks, ids } = this.#free(this.tracks);
    return tracks.map((track) => ({ ...track, clips: track.clips.filter((clip) => ids.has(clip.id)) })).filter((track) => track.clips.length);
  }

  /** The chosen pieces as a small project of their own. */
  piece(): Project | null {
    const tracks = this.#pieces();
    if (!this.project || !tracks.length) return null;
    const clips = tracks.flatMap((track) => track.clips);
    return edit.extract(this.project, tracks, clips.length === 1 ? clips[0].name : this.project.name || clips[0].name);
  }

  copy(): boolean {
    const clips = this.piece();
    if (!clips || !this.project) return false;
    const length = this.range ? this.range.to - this.range.from : edit.lengthOf(clips.tracks);
    // A stretch keeps the silence at its start.
    const lead = this.range ? Math.min(...this.#pieces().flatMap((track) => track.clips.map((clip) => clip.start))) - this.range.from : 0;
    this.#held = { project: this.project.id, tracks: clips.tracks.map((track) => ({ ...track, clips: edit.shift(track.clips, lead) })), length };
    this.#copying = this.flush().then(() => call("studio_copy", { clips })).catch(() => {});
    return true;
  }

  cut() {
    if (this.copy()) this.delete();
  }

  /**
   * What was copied here, or files that were copied in any other program. It begins where the line was
   * when somebody asked for it, also while it moves.
   */
  async paste() {
    const at = this.spot ?? 0;
    await this.#copying;
    const { own, files } = await call("studio_clipboard").catch(() => ({ own: false, files: [] as string[] }));
    if (this.#held && (own || !files.length) && this.#held.project === this.project?.id) return this.insert(this.#held.tracks, this.#held.length, at);
    if (files.length) await this.addFiles(files, { at, paste: true });
    else toast(t("studio.nothingToPaste"));
  }

  /** Puts pieces in place of the selected stretch, or at a moment, on tracks that have room there. Nothing else moves. */
  insert(pieces: Track[], length: number, to: number) {
    if (!this.project) return;
    const { range } = this;
    const at = edit.whole(range?.from ?? to);
    let tracks = this.tracks;
    if (range) tracks = tracks.map((track) => (range.tracks.has(track.id) ? { ...track, clips: edit.cutOut(track.clips, range.from, range.to, true) } : track));
    const ids = new Set<Id>();
    const first = Math.max(0, tracks.findIndex((track) => track.id === (range ? [...range.tracks][0] : this.track)));
    pieces.forEach((piece, index) => {
      const clips = piece.clips.map((clip) => ({ ...clip, id: edit.newId(), start: edit.whole(clip.start + at) }));
      clips.forEach((clip) => ids.add(clip.id));
      const wanted = tracks[first + index];
      if (range && wanted) {
        const rest = edit.isFree(wanted.clips, at, at + length) ? wanted.clips : edit.makeRoom(wanted.clips, at, length);
        tracks = tracks.with(first + index, { ...wanted, clips: [...rest, ...clips] });
        return;
      }
      const to = edit.roomFor(tracks, clips, first + index);
      tracks = to < 0 ? [...tracks, { ...this.makeTrack(), clips }] : tracks.with(to, { ...tracks[to], clips: [...tracks[to].clips, ...clips] });
    });
    this.setTracks(tracks);
    this.select(ids);
    // What plays goes on.
    if (!this.playing) this.put(at + length);
  }

  duplicate() {
    const pieces = this.#pieces();
    if (!pieces.length) return;
    const clips = pieces.flatMap((track) => track.clips);
    const [from, to] = this.range ? [this.range.from, this.range.to] : [Math.min(...clips.map((clip) => clip.start)), Math.max(...clips.map(edit.endOf))];
    let tracks = this.tracks;
    const ids = new Set<Id>();
    for (const piece of pieces) {
      const at = tracks.findIndex((track) => track.id === piece.id);
      const copies = edit.shift(piece.clips, to - from).map((clip) => ({ ...clip, id: edit.newId() }));
      copies.forEach((clip) => ids.add(clip.id));
      const rest = edit.isFree(tracks[at].clips, to, to + to - from) ? tracks[at].clips : edit.makeRoom(tracks[at].clips, to, to - from);
      tracks = tracks.with(at, { ...tracks[at], clips: [...rest, ...copies] });
    }
    this.setTracks(tracks);
    this.select(ids);
  }

  // Adding

  /** Brings a recording in. Without a place it goes to the cursor, on a track with room. */
  async add(from: AddMedia, place: Place = {}): Promise<Clip | null> {
    if (!this.project && !(await this.start())) return null;
    const { id } = this.project!;
    // Where the line is now, not where it has gone by the time the sound is ready.
    place = { ...place, at: place.at ?? this.spot };
    this.adding++;
    const media = await attempt(call("studio_add", { from }));
    this.adding--;
    if (!media || this.project?.id !== id) return null;
    return this.place(media, place);
  }

  place(media: Media, { at, track, paste, color, shape }: Place = {}): Clip {
    const project = this.project!;
    const first = this.empty;
    media = { ...media, duration: this.#lengths.get(media.id) ?? media.duration };
    const clip = { ...edit.newClip(media, first && at == null ? 0 : Math.max(0, at ?? this.here)), ...shape };
    // The same recording can be added more than once.
    const known = project.media.some((other) => other.id === media.id);
    this.project = { ...project, media: known ? project.media : [...project.media, media], name: project.name || media.name };
    if (paste && !first) {
      this.insert([{ ...this.makeTrack(), clips: [{ ...clip, start: 0 }] }], clip.length, clip.start);
      return clip;
    }
    const make = () => ({ ...this.makeTrack(), ...(color === undefined ? {} : { color }) });
    const wanted = this.tracks.findIndex((item) => item.id === (track ?? this.track));
    const free = (item: Track) => edit.isFree(item.clips, clip.start, edit.endOf(clip));
    // Dropped below the last track, it gets one of its own.
    const to = track === null ? -1 : track || (wanted >= 0 && free(this.tracks[wanted])) ? wanted : this.tracks.findIndex(free);
    const tracks = to >= 0 ? this.tracks.with(to, { ...this.tracks[to], clips: [...this.tracks[to].clips, clip] }) : [...this.tracks, { ...make(), clips: [clip] }];
    this.setTracks(edit.settle(tracks, new Set([clip.id]), make));
    this.select([clip.id]);
    if (first) this.view.fit();
    else if (!this.playing) this.view.show(clip.start, edit.endOf(clip));
    return clip;
  }

  async addFiles(paths: string[], place: Place = {}) {
    // Where the line is now, not where it has gone by the time they were looked at.
    if (this.playing || place.paste) place = { ...place, at: place.at ?? this.spot ?? 0 };
    const files = await attempt(call("scan_paths", { paths }));
    if (!files) return;
    if (!files.length) return void toast(t("add.nothingFound"), { tone: "bad" });
    let { at, track } = place;
    for (const file of files) {
      const clip = await this.add({ type: "file", path: file.path }, { ...place, at, track });
      // One after the other, in the order they came in.
      if (clip && at != null) [at, track] = [clip.start + clip.length, this.track];
      else if (clip && !place.paste) this.put(clip.start + clip.length);
    }
  }

  /** Without a microphone the way out is in the settings. */
  async #listened<T>(work: Promise<T>): Promise<T | undefined> {
    try {
      return await work;
    } catch (error) {
      const { kind } = error as AppError;
      const run = () => ((app.settingsSection = "audio"), (app.page = "settings"));
      toast(describe(error), { tone: "bad", ...(kind === "noMic" || kind === "micSilent" ? { action: { label: t("tab.settings"), run } } : {}) });
    }
  }

  async record() {
    if (this.recording) {
      const { at } = this.recording;
      const now = performance.now();
      const heard = this.#heard;
      const end = heard ?? this.here;
      this.recording = null;
      this.#deafen?.();
      const sounds = this.#listener.finish(now);
      this.stop();
      this.put(end);
      const draft = await this.#listened(call("stop_recording"));
      if (draft) {
        // The microphone needs a moment to open, so the end is what counts.
        const start = end - draft.duration - (heard === null && !sounds.length ? 0 : THERE_AND_BACK);
        const isWhole = Math.abs(start - at) < SLOW_MIC;
        const media = await this.add({ type: "draft", id: draft.id }, { at: isWhole ? Math.max(0, start) : at });
        call("drop_draft", { id: draft.id }).catch(() => {});
        if (media) this.change((clip) => ({ ...clip, name: t("studio.recording") }));
      }
      for (const sound of sounds) await this.#keep(sound, end - (now - sound.since) / 1000);
      return;
    }
    if (!this.project && !(await this.start())) return;
    if (!(await this.#listened(call("start_recording").then(() => true)))) return;
    const at = this.spot ?? 0;
    const goesOn = this.playing && !this.playing.paused && this.#plain;
    this.recorded = 0;
    this.recording = { at, since: performance.now() };
    this.#listener = new Listener();
    this.#deafen = $effect.root(() => {
      $effect(() => this.#listener.hear(app.playing.filter((item) => app.byId.has(item.sound)), performance.now()));
    });
    // The rest plays along, but only for whoever records. What plays already is not interrupted.
    if (!goesOn) this.#playAlong();
  }

  /** Puts a sound that was played while somebody recorded to where it was heard. */
  async #keep({ sound, from, length, cut }: Overheard, start: number) {
    // It played before the project begins.
    const missed = Math.max(0, -start);
    if (missed >= length) return;
    const shape = { from: from + missed, length: length - missed, fadeOut: cut ? Math.min(FADE, (length - missed) / 2) : 0, gain: app.byId.get(sound)?.volume ?? 1 };
    await this.add({ type: "sound", id: sound }, { at: Math.max(0, start), shape });
  }

  /** From where the recording has got to, so that both always fit. */
  #playAlong() {
    if (this.here < this.length) this.play({ at: this.here, along: true });
  }

  /** Where the song is while somebody records along with it. */
  get #heard(): number | null {
    const { playing } = this;
    return playing && !playing.paused ? this.report.position + (performance.now() - this.report.at) / 1000 : null;
  }

  // Tools

  /** Drops everything but the voice, with the best filter there is. */
  async keepVoice(strength: number) {
    if (this.busy) return;
    this.busy = "noise.fetching";
    const strong = await needStrongFilter();
    this.busy = null;
    await this.run({ type: "voice", filter: strong ? "strong" : "balanced", strength }, "studio.removingNoise");
  }

  /** Runs a tool on the recordings behind the chosen clips, or behind all of them. */
  async run(tool: Tool, label: Key, all = false) {
    if (!this.project || this.busy) return;
    const everything = new Set(this.tracks.flatMap((track) => track.clips.map((clip) => clip.id)));
    const { tracks, range } = this;
    const free = all ? { tracks, ids: everything } : this.#free(tracks);
    const clips = free.tracks.flatMap((track) => track.clips.filter((clip) => free.ids.has(clip.id)));
    if (!clips.length) return;
    // Pieces of one recording are worked on together, so that they still fit each other.
    const stretches = new Map<Id, [number, number]>();
    for (const clip of clips) {
      const [from, to] = edit.stretchOf(clip);
      const known = stretches.get(clip.media) ?? [from, to];
      stretches.set(clip.media, [Math.min(from, known[0]), Math.max(to, known[1])]);
    }
    const { id } = this.project;
    this.busy = label;
    await this.flush();
    const made = new Map<Id, { media: Media; from: number }>();
    let failure: unknown = null;
    for (const [media, [from, to]] of stretches) {
      this.working = media;
      try {
        made.set(media, { media: await call("studio_tool", { media, from, to, tool }), from });
      } catch (error) {
        if ((error as AppError).kind === "cancelled") {
          made.clear();
          failure = null;
          break;
        }
        failure = error;
      }
    }
    this.busy = this.working = null;
    if (failure) toast(describe(failure), { tone: "bad" });
    if (!made.size || this.project?.id !== id) return;
    // Some tools take long enough to go on working meanwhile. Only what was cut for a selection is lost.
    const moved = this.tracks !== tracks;
    if (moved && range && !all) return void toast(t("studio.dj.changed"));
    const swap = (clip: Clip) => {
      const next = made.get(clip.media);
      return next ? { ...clip, media: next.media.id, from: Math.max(0, clip.from - next.from) } : clip;
    };
    this.project = { ...this.project, media: [...this.project.media, ...[...made.values()].map((item) => item.media)] };
    this.setTracks(edit.mapClips(moved ? this.tracks : free.tracks, free.ids, swap));
    if (this.range) this.select(free.ids);
  }

  /** Learns the noise from the selected stretch and takes it out of the whole recording. */
  async learnNoise(strength: number) {
    const { range } = this;
    const clip = this.chosen[0];
    if (!range || !clip) return;
    const [a, b] = [Math.max(range.from, clip.start), Math.min(range.to, edit.endOf(clip))].map((at) => edit.sourceAt(clip, at - clip.start));
    const sample: [number, number] = [Math.min(a, b), Math.max(a, b)];
    this.select(this.tracks.flatMap((track) => track.clips.filter((other) => other.media === clip.media).map((other) => other.id)));
    await this.run({ type: "noise", strength, sample }, "studio.removingNoise");
  }

  /** Cuts the pauses out of the chosen clips and pulls the rest together. */
  async cutSilences() {
    if (!this.project || this.busy) return;
    const { tracks, ids } = this.#free(this.tracks);
    this.busy = "studio.cuttingSilences";
    await this.flush();
    let count = 0;
    const next: Track[] = [];
    for (const track of tracks) {
      let clips = track.clips;
      for (const clip of track.clips.filter((clip) => ids.has(clip.id)).sort((a, b) => b.start - a.start)) {
        const [from, to] = edit.stretchOf(clip);
        const quiet = (await attempt(call("studio_silences", { media: clip.media, from, to, below: 40, shortest: 0.35 }))) ?? [];
        const heard = quiet.map(([a, b]) => [a, b].map((at) => clip.start + (clip.reverse ? to - at : at - from) / clip.speed).sort((x, y) => x - y)).sort((x, y) => y[0] - x[0]);
        for (const [a, b] of heard) {
          clips = edit.cutOut(clips, edit.whole(a), edit.whole(b), true);
          count++;
        }
      }
      next.push(clips === track.clips ? track : { ...track, clips });
    }
    this.busy = null;
    if (count) {
      this.range = null;
      this.setTracks(next);
    }
    toast(count ? tn("studio.silencesCut", count) : t("studio.noSilences"));
  }

  /** Brings the chosen clips to the same loudness. */
  async evenOut() {
    if (!this.project || this.busy) return;
    const TARGET = -16;
    const { tracks, ids } = this.#free(this.tracks);
    this.busy = "studio.evening";
    await this.flush();
    const gains = new Map<Id, number>();
    for (const clip of tracks.flatMap((track) => track.clips)) {
      if (!ids.has(clip.id)) continue;
      const [from, to] = edit.stretchOf(clip);
      const found = await attempt(call("studio_loudness", { media: clip.media, from, to }));
      if (!found || found.peak < 1e-4) continue;
      gains.set(clip.id, Math.min(5, 0.98 / found.peak, 10 ** ((TARGET - found.loudness) / 20)));
    }
    this.busy = null;
    if (this.range) this.select(ids);
    this.setTracks(edit.mapClips(tracks, ids, (clip) => ({ ...clip, gain: gains.get(clip.id) ?? clip.gain })));
  }

  /** The television beep over a word. */
  async censor() {
    const { range } = this;
    if (!range || !this.project || this.busy) return;
    this.busy = "studio.censoring";
    const media = await attempt(call("studio_make", { what: "beep", seconds: range.to - range.from, hertz: 1000 }));
    this.busy = null;
    if (!media || !this.project) return;
    this.project = { ...this.project, media: [...this.project.media, media] };
    const ids = new Set<Id>();
    this.setTracks(this.tracks.map((track) => {
      if (!range.tracks.has(track.id)) return track;
      const { inside, outside } = edit.divide(track.clips, range.from, range.to);
      if (!inside.length) return track;
      const clip = { ...edit.newClip({ ...media, name: t("studio.beep") }, range.from), length: Math.min(media.duration, range.to - range.from), gain: 0.5 };
      ids.add(clip.id);
      return { ...track, clips: [...outside, clip] };
    }));
    this.select(ids);
  }

  // Tempo

  setTempo(tempo: Tempo | null) {
    if (!this.project) return;
    if (tempo && !this.tempo) this.grid = true;
    this.commit({ ...this.project, tempo });
  }

  /** The pulse of every recording behind some clips. Says so if there is none. */
  async #beatsOf(clips: Clip[]): Promise<Map<Id, Beats>> {
    const found = new Map<Id, Beats>();
    this.busy = "studio.findingBeat";
    await this.flush();
    for (const media of new Set(clips.map((clip) => clip.media))) {
      const beats = await pulse.find(media);
      if (beats) found.set(media, beats);
    }
    this.busy = null;
    if (!found.size) toast(t("studio.noBeat"), { tone: "bad" });
    return found;
  }

  #tempoOf(clip: Clip, beats: Beats): Tempo {
    const bpm = Math.round(beats.bpm * clip.speed * 100) / 100;
    return { bpm, start: firstBar(bpm, clip.start + (firstBeatIn(clip, beats) ?? 0)) };
  }

  /** The project goes as fast as the chosen clip. */
  async takeTempo() {
    const { chosen } = this;
    if (!chosen.length || this.busy) return;
    const { id } = this.project!;
    const beats = await this.#beatsOf(chosen);
    const clip = chosen.find((clip) => beats.has(clip.media));
    if (clip && this.project?.id === id) this.setTempo(this.#tempoOf(clip, beats.get(clip.media)!));
  }

  /** The chosen clips go as fast as the project, with their bars on its bars. */
  async matchTempo() {
    if (!this.project || this.busy) return;
    const free = this.#free(this.tracks);
    const { project } = this;
    const beats = await this.#beatsOf(this.chosen);
    // Somebody went on working meanwhile.
    if (!beats.size || this.project !== project) return;
    const fits = (clip: Clip) => free.ids.has(clip.id) && beats.has(clip.media);
    const first = free.tracks.flatMap((track) => track.clips.filter(fits))[0];
    if (!first) return;
    const tempo = this.tempo ?? this.#tempoOf(first, beats.get(first.media)!);
    const tracks = free.tracks.map((track) => {
      const ids = new Set(track.clips.filter(fits).map((clip) => clip.id));
      if (!ids.size) return track;
      const { clips } = edit.withSpeed(track, ids, (clip) => clip.speed * fitting(beats.get(clip.media)!.bpm * clip.speed, tempo.bpm));
      const lead = clips.filter((clip) => ids.has(clip.id)).sort((a, b) => a.start - b.start)[0];
      const beat = firstBeatIn(lead, beats.get(lead.media)!);
      if (beat === null) return { ...track, clips };
      const by = nearestLine(tempo, lead.start + beat, BAR) - lead.start - beat;
      return { ...track, clips: edit.shift(clips, lead.start + by < 0 ? by + beatOf(tempo) * BAR : by, lead.start) };
    });
    if (this.range) this.select(free.ids);
    this.commit({ ...project, tempo, tracks: edit.settle(tracks, free.ids, this.makeTrack) });
  }

  // Saving

  async save(sound: Id | null, title?: string, collections: Id[] = []): Promise<Sound | undefined> {
    if (!this.project || this.busy) return;
    this.busy = "studio.saving";
    await this.flush();
    const saved = await attempt(call("studio_save", { sound, options: sound ? {} : { title, collections } }));
    this.busy = null;
    if (!saved || !this.project) return;
    if (!sound) {
      this.project = { ...this.project, sound: saved.id, name: title || this.project.name };
      this.send();
    }
    toast(t("studio.saved", { title: saved.title }), {
      action: { label: t("studio.showSound"), run: () => ((app.shelf = "all"), (app.page = "sounds")) },
    });
    return saved;
  }

  async export(path: string) {
    if (!this.project || this.busy) return;
    this.busy = "studio.exporting";
    await this.flush();
    const { range } = this;
    const done = await attempt(call("studio_export", { from: range?.from ?? null, to: range?.to ?? null, path }).then(() => true));
    this.busy = null;
    if (done) toast(t("studio.exported"));
  }

  // Playing

  /** Where the line is, also between two reports while it moves. */
  get here(): number {
    const { playing, recording } = this;
    if (recording) return recording.at + (performance.now() - recording.since) / 1000;
    if (!playing) return this.cursor;
    const passed = playing.paused ? 0 : (performance.now() - this.report.at) / 1000;
    return this.lineAt((passed ? this.report.position : playing.clock) + passed);
  }

  /** Where a new sound goes. The first one goes to the beginning. */
  get spot(): number | null {
    return this.empty ? null : this.here;
  }

  /** Where the line will stop or go around. */
  get goal(): number {
    return this.#round.to ?? this.end;
  }

  /** Where the line is when playing has got to `at` by the clock: it goes around, or waits at the end. */
  lineAt(at: number): number {
    const { from, looped } = this.#round;
    const end = this.goal;
    if (looped && at >= end && end - from > 0.01) return from + ((at - from) % (end - from));
    return Math.min(at, Math.max(end, from));
  }

  /** From one moment to another the short way, which can lead over the end of a loop. */
  apart(from: number, to: number): number {
    const { looped, from: first } = this.#round;
    const round = looped ? this.goal - first : Infinity;
    const way = to - from;
    return Math.abs(way) > round / 2 ? way - Math.sign(way) * round : way;
  }

  /**
   * With `until` it ends there. `along` with a recording, nothing goes around in circles. `again` is
   * for what plays already and only changes how.
   */
  async play({ at, until, quiet = false, along = false, again = false }: { at?: number; until?: number; quiet?: boolean; along?: boolean; again?: boolean } = {}) {
    if (this.empty) return;
    const line = at === undefined || again ? this.#line : "put";
    let part = until === undefined && !along ? this.part : null;
    let from = at ?? (line === "left" ? null : this.cursor);
    if (part && from !== null && (from < part.from || from >= part.to - 0.02)) {
      // Whoever puts the line somewhere else wants to hear that.
      if (line === "put" && !again) part = null;
      else from = part.from;
    }
    if (!part && from !== null && from >= this.end - 0.02 && !along) from = 0;
    from ??= part?.from ?? 0;
    const looped = this.looping && until === undefined && !along;
    const start = part?.from ?? 0;
    const goesOn = again || line === "paused";
    if (!goesOn) this.#home = { at: from, line: line === "put" && !quiet ? "put" : "left" };
    else if (!this.#home || this.#home.at < start || this.#home.at >= (part?.to ?? this.end)) this.#home = { at: start, line: "left" };
    this.#round = { from: until === undefined ? start : from, to: until ?? part?.to ?? null, looped };
    const region = this.#region();
    this.#sentRegion = region;
    this.#from = this.cursor = from;
    this.#line = "left";
    this.#stopped = false;
    this.#quiet = quiet;
    const toOthers = this.toOthers && !quiet && !along;
    this.#plain = !region && !toOthers;
    if (!again) this.view.attend();
    await this.flush();
    await attempt(call("studio_play", { at: from, from: region?.from ?? null, to: region?.to ?? null, looped, toOthers }));
  }

  /** What the other side has to keep to. Without it everything plays, until the last echo is gone. */
  #region(): { from: number; to: number } | null {
    const { from, to, looped } = this.#round;
    return to !== null ? { from, to } : looped ? { from: 0, to: this.end } : null;
  }
  #sentRegion: { from: number; to: number } | null = null;
  #stopped = false;
  #quiet = false;

  /** What goes around in circles has become longer or shorter. */
  #goAlong() {
    const { playing } = this;
    if (!playing || playing.paused || this.recording || !this.#round.looped) return;
    const { from, to } = this.#round;
    if (to !== null && this.part) this.#round = { ...this.part, looped: true };
    const [now, before] = [this.#region(), this.#sentRegion];
    if (now?.from === before?.from && now?.to === before?.to) return void (this.#round = { from, to, looped: true });
    this.play({ at: this.here, again: true, quiet: this.#quiet });
  }

  /** Around and around, or once. Also for what plays already. */
  loop() {
    this.looping = !this.looping;
    const { playing } = this;
    if (playing && !playing.paused && !this.recording) this.play({ at: this.here, again: true, quiet: this.#quiet });
  }

  stop() {
    const { playing } = this;
    if (!playing) return;
    this.#stopped = true;
    this.cursor = this.here;
    this.#line = "paused";
    call("stop", { id: playing.id }).catch(() => {});
  }

  toggle() {
    const { playing } = this;
    // The recording goes on either way.
    if (this.recording) return playing ? this.stop() : this.#playAlong();
    if (!playing) return void this.play();
    if (playing.paused) return void attempt(call("pause", { id: playing.id, paused: false }));
    this.stop();
  }

  /** Playing ended by itself: back to where it began, to hear it again. */
  ended() {
    if (this.#stopped || !this.#home) return;
    this.cursor = this.#home.at;
    this.#line = this.#home.line;
    this.view.back(this.cursor);
  }

  /** Moves the line, and what plays with it. Playing starts there. */
  go(at: number) {
    if (this.recording) return;
    this.mark(edit.whole(at));
    if (this.playing) this.play({ at: this.cursor });
  }

  /** Puts the line where playing is meant to start. */
  mark(at: number) {
    this.cursor = Math.max(0, at);
    this.#line = "put";
  }

  /** Puts the line where the next sound or cut goes. Playing starts at the beginning all the same. */
  put(at: number) {
    this.cursor = Math.max(0, edit.whole(at));
    this.#line = "left";
  }
}

export const studio = new Studio();
