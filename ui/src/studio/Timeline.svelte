<script lang="ts">
  // The tracks and everything that is done on them with the pointer.
  import { flushSync, onDestroy, onMount } from "svelte";
  import type { Clip, Id, Line, Track } from "../lib/api";
  import { call } from "../lib/bridge";
  import { dragOut, isOutside } from "../lib/drag";
  import { t } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { paint } from "../lib/palette";
  import Cursor from "./Cursor.svelte";
  import { GAP, RULER, STRIP, TOP_LEVEL, drawBeats, drawClip, drawRuler, forgetWidths, prepare, raised, readTheme } from "./draw";
  import * as edit from "./edit";
  import { animate, forgetPaint, isStill, paintNow, paintSoon } from "./frames";
  import Overview from "./Overview.svelte";
  import Spots from "./dj/Spots.svelte";
  import { studio } from "./studio.svelte";
  import { pulse } from "./beats.svelte";
  import { firstBeatIn, gridStep, nearestLine } from "./tempo";
  import { tiles } from "./tiles";
  import TrackHead from "./TrackHead.svelte";
  import { waves } from "./waves.svelte";

  let { menu }: { menu: (at: number, clip: Clip | null) => MenuItem[] } = $props();

  const { view } = studio;
  let canvas = $state<HTMLCanvasElement | null>(null);
  let over = $state<HTMLCanvasElement | null>(null);
  /** Pixels scrolled down. */
  let top = $state(0);
  let hovered = $state<Id | null>(null);
  let cursorStyle = $state("default");
  /** A moment that something snapped to. */
  let guide = $state<number | null>(null);
  let lifted = $state.raw<Set<Id>>(new Set());
  /** What a drag along the names has passed over. */
  let swept = $state.raw<{ from: number; to: number; first: number; last: number } | null>(null);
  /** A track that is about to be made for what is dragged below the last one. */
  let extra = $state(false);

  const count = $derived(studio.tracks.length + (extra ? 1 : 0));
  const lane = $derived(Math.min(190, Math.max(84, (view.height - RULER - 52) / Math.max(1, studio.tracks.length) - GAP)));
  const content = $derived(count * (lane + GAP) + 48);
  const deepest = $derived(Math.max(0, content - (view.height - RULER)));
  $effect(() => {
    if (top > deepest) top = deepest;
  });

  const xOf = (at: number) => (at - view.from) * view.scale;
  const yOf = (index: number) => RULER + index * (lane + GAP) - top;
  const timeAt = (x: number) => view.from + x / view.scale;
  const laneAt = (y: number) => Math.floor((y - RULER + top) / (lane + GAP));
  const nameOf = (clip: Clip) => clip.name || studio.media.get(clip.media)?.name || "";

  /** The clips of each track from left to right. The last one drawn lies on top. */
  const rows = $derived(studio.tracks.map((track) => [...track.clips].sort((a, b) => a.start - b.start)));

  // Painting

  let themeVersion = $state(0);
  onMount(() => {
    const watcher = new MutationObserver(() => themeVersion++);
    watcher.observe(document.documentElement, { attributeFilter: ["data-theme", "style"] });
    document.fonts.ready.then(() => (forgetWidths(), themeVersion++));
    return () => watcher.disconnect();
  });
  const theme = $derived.by(() => (void themeVersion, readTheme()));

  /** The clips, and what is drawn over them. They are painted when something about them changed. */
  const [scene, marks] = [{}, {}];
  onDestroy(() => [scene, marks].forEach(forgetPaint));

  $effect(() => {
    const { tracks, clips, line } = studio;
    const { from, scale, width, height } = view;
    void waves.version;
    const solo = tracks.some((track) => track.solo);
    const node = canvas;
    const [look, sorted, tall, h, scrolled, taken, id, places, beats] = [theme, rows, lane, hovered, top, lifted, studio.track, count, studio.grid ? studio.tempo : null];
    if (!node) return;
    void scrolled;
    const paintAll = () => {
      tiles.begin();
      const context = prepare(node, width, height);
      context.save();
      context.beginPath();
      context.rect(0, RULER, width, height - RULER);
      context.clip();
      const seen = { from, scale, width };
      const later: (() => void)[] = [];
      for (let index = 0; index < places; index++) {
        const y = yOf(index);
        if (y > height || y + tall < RULER) continue;
        const track = tracks[index] as Track | undefined;
        context.globalAlpha = track ? 1 : 0.6;
        context.fillStyle = track?.id === id && tracks.length > 1 ? look.hover : look.lane;
        context.fillRect(0, y, width, tall);
        context.globalAlpha = 1;
        if (!track) continue;
        const silent = track.muted || (solo && !track.solo);
        for (const clip of sorted[index]) {
          const isLifted = taken.has(clip.id);
          const one = () =>
            drawClip(context, look, clip, nameOf(clip), { color: paint(track.color), selected: clips.has(clip.id), hovered: h === clip.id, silent, lifted: isLifted, line }, seen, y + 2, tall - 4);
          if (isLifted) later.push(one);
          else one();
        }
      }
      later.forEach((one) => one());
      context.restore();
      if (beats) drawBeats(context, look, beats, from, scale, width, yOf(places) - GAP - RULER);
      drawRuler(context, look, from, scale, width);
      if (tiles.behind) paintSoon(scene, paintAll);
    };
    paintSoon(scene, paintAll);
  });

  /** The cursor while playing: between two reports it goes on by the clock. */
  let shownAt = $state(0);
  $effect(() => {
    const { playing } = studio;
    if (playing) studio.report = { position: playing.clock, at: performance.now() };
  });
  const moving = $derived(!!studio.playing && !studio.playing.paused);
  $effect(() => {
    if (!moving && !studio.recording) shownAt = studio.playing?.position ?? studio.cursor;
  });
  $effect(() => {
    if (!moving || studio.recording) return;
    let shown = studio.lineAt(studio.report.position);
    return animate((passed) => {
      const { position, at } = studio.report;
      const real = studio.lineAt(position + (performance.now() - at) / 1000);
      shown = studio.lineAt(shown + passed / 1000);
      const off = studio.apart(shown, real);
      shown = Math.abs(off) > 0.12 ? real : shown + off * 0.08;
      shownAt = shown;
      if (!busy) view.follow(shown, passed, studio.goal);
      return true;
    });
  });

  // Playing that ended by itself.
  let wasPlaying = false;
  $effect(() => {
    const now = !!studio.playing;
    if (wasPlaying && !now) studio.ended();
    wasPlaying = now;
  });

  $effect(() => {
    const { recording } = studio;
    if (!recording) return;
    return animate((passed) => {
      studio.recorded = (performance.now() - recording.since) / 1000;
      shownAt = recording.at + studio.recorded;
      view.follow(shownAt, passed);
      return true;
    });
  });
  // Paused from somewhere else, it would go on in the wrong place.
  $effect(() => {
    if (studio.recording && studio.playing?.paused) studio.stop();
  });

  $effect(() => {
    const { range, tracks, carried, recording, part, looping } = studio;
    const { width, height, scale } = view;
    void [view.from, top, lane];
    const [look, snapped, node, target, passed, length] = [theme, guide, over, carriedTo, swept, recording ? studio.recorded : 0];
    if (!node) return;
    paintSoon(marks, () => {
      const context = prepare(node, width, height);
      if (part && !recording) {
        // What playing keeps to.
        const [x0, x1] = [Math.max(-4, xOf(part.from)), Math.min(width + 4, xOf(part.to))];
        context.fillStyle = look.text;
        context.globalAlpha = looping ? 0.95 : 0.55;
        context.beginPath();
        context.roundRect(x0, RULER - 4, Math.max(3, x1 - x0), 3, 1.5);
        context.fill();
        context.globalAlpha = 1;
      }
      context.beginPath();
      context.rect(0, RULER, width, height - RULER);
      context.save();
      context.clip();
      if (range) {
        const [x0, x1] = [Math.max(-4, xOf(range.from)), Math.min(width + 4, xOf(range.to))];
        tracks.forEach((track, index) => {
          if (!range.tracks.has(track.id)) return;
          const y = yOf(index);
          context.fillStyle = look.text;
          context.globalAlpha = 0.24;
          context.fillRect(x0, y, x1 - x0, lane);
          context.globalAlpha = 1;
          context.fillRect(x0 - 1, y, 2, lane);
          context.fillRect(x1 - 1, y, 2, lane);
          for (const x of [x0, x1]) {
            context.beginPath();
            context.roundRect(x - 3.5, y + lane / 2 - 13, 7, 26, 3.5);
            context.fill();
          }
        });
      }
      if (passed) {
        const [x0, x1] = [xOf(passed.from), xOf(passed.to)];
        context.fillStyle = look.text;
        for (let index = passed.first; index <= passed.last; index++) {
          context.globalAlpha = 0.3;
          context.beginPath();
          context.roundRect(x0, yOf(index) + 2, Math.max(2, x1 - x0), STRIP, 7);
          context.fill();
        }
        context.globalAlpha = 1;
      }
      if (carried && target) {
        const y = yOf(target.lane);
        const w = Math.max(40, (carried.duration ?? 2) * scale);
        context.globalAlpha = 0.75;
        context.fillStyle = carried.color;
        context.beginPath();
        context.roundRect(xOf(target.at), y + 2, w, lane - 4, 9);
        context.fill();
        context.globalAlpha = 1;
      }
      if (recording) {
        context.fillStyle = "#ff7d68";
        context.globalAlpha = 0.35;
        context.fillRect(xOf(recording.at), RULER, length * scale, height);
        context.globalAlpha = 1;
      }
      if (snapped !== null) {
        context.strokeStyle = look.text;
        context.setLineDash([3, 4]);
        context.beginPath();
        context.moveTo(Math.round(xOf(snapped)) + 0.5, RULER);
        context.lineTo(Math.round(xOf(snapped)) + 0.5, height);
        context.stroke();
        context.setLineDash([]);
      }
      context.restore();
    });
  });

  // Pointer

  type Hit =
    /** `gap` is the free space next to the names of clips. */
    | { kind: "ruler" | "lane" | "gap" | "none" }
    | { kind: "range"; side: "from" | "to" }
    | { kind: "body" | "strip" | "start" | "end" | "fadeIn" | "fadeOut" | "line"; clip: Clip; track: Track }
    | { kind: "point"; clip: Clip; track: Track; index: number };

  const CURSORS: Record<Hit["kind"], string> = {
    ruler: "default", lane: "text", gap: "crosshair", none: "default", range: "ew-resize", body: "text", strip: "pointer", start: "ew-resize", end: "ew-resize",
    fadeIn: "pointer", fadeOut: "pointer", line: "copy", point: "move",
  };

  function hitAt(x: number, y: number): Hit {
    if (y < RULER) return { kind: "ruler" };
    const index = laneAt(y);
    const track = studio.tracks[index];
    if (!track) return { kind: "none" };
    const { range } = studio;
    if (range?.tracks.has(track.id)) {
      if (Math.abs(x - xOf(range.from)) < 6) return { kind: "range", side: "from" };
      if (Math.abs(x - xOf(range.to)) < 6) return { kind: "range", side: "to" };
    }
    const inside = y - yOf(index) - 2;
    const clip = rows[index].findLast((clip) => x >= xOf(clip.start) - 3 && x <= xOf(edit.endOf(clip)) + 3);
    if (!clip) return { kind: inside < STRIP ? "gap" : "lane" };
    const [left, right] = [xOf(clip.start), xOf(edit.endOf(clip))];
    const long = right - left;
    const { line } = studio;
    if (line) {
      const index = clip[line].findIndex(([at, value]) => Math.hypot(x - left - at * view.scale, inside - levelY(raised(line, value))) < 9);
      if (index >= 0) return { kind: "point", clip, track, index };
    }
    const grip = Math.min(7, long / 5);
    if (!line && long > 44 && (studio.clips.has(clip.id) || hovered === clip.id)) {
      const near = (at: number) => Math.hypot(x - Math.min(Math.max(at, left + 9), right - 10), inside - STRIP - 8) < 8;
      if (near(left + clip.fadeIn * view.scale)) return { kind: "fadeIn", clip, track };
      if (near(right - clip.fadeOut * view.scale)) return { kind: "fadeOut", clip, track };
    }
    if (x < left + grip) return { kind: "start", clip, track };
    if (x > right - grip) return { kind: "end", clip, track };
    if (inside < STRIP) return { kind: "strip", clip, track };
    return { kind: line ? "line" : "body", clip, track };
  }

  // Heights of the volume line inside a clip, counted from the clip's own top.
  const levelY = (level: number) => STRIP + 5 + (1 - Math.min(TOP_LEVEL, level) / TOP_LEVEL) * (lane - 4 - STRIP - 10);
  const valueFrom = (line: edit.LineName, inside: number) => {
    const level = (1 - (inside - STRIP - 5) / (lane - 4 - STRIP - 10)) * TOP_LEVEL;
    return (Math.abs(level - 1) < 0.05 ? 1 : Math.min(TOP_LEVEL, Math.max(0, level))) - raised(line, 0);
  };

  /** Pulls a moment towards edges, the cursor and the beats. */
  function snap(at: number, except: Set<Id> = new Set(), others: number[] = []): number {
    const near = 8 / view.scale;
    let best: number | null = null;
    const marks = [0, studio.cursor, ...others];
    if (studio.tempo && studio.grid) marks.push(nearestLine(studio.tempo, at, Math.min(1, gridStep(studio.tempo, view.scale, 24))));
    for (const track of studio.tracks) for (const clip of track.clips) if (!except.has(clip.id)) marks.push(clip.start, edit.endOf(clip));
    for (const mark of marks) if (Math.abs(mark - at) < Math.min(near, best === null ? Infinity : Math.abs(best - at))) best = mark;
    guide = best;
    return edit.whole(best ?? at);
  }

  /** A drag is going on. */
  let busy = false;

  function place(event: PointerEvent | MouseEvent | WheelEvent): [number, number] {
    const box = over!.getBoundingClientRect();
    return [event.clientX - box.left, event.clientY - box.top];
  }

  function hover(event: PointerEvent) {
    if (busy) return;
    const hit = hitAt(...place(event));
    const isChosen = hit.kind === "strip" && studio.clips.has(hit.clip.id);
    cursorStyle = isChosen ? "grab" : CURSORS[hit.kind];
    hovered = "clip" in hit ? hit.clip.id : null;
    studio.pointed = hit.kind === "strip" || hit.kind === "gap" ? "name" : hit.kind === "body" || hit.kind === "lane" ? "wave" : null;
  }

  function down(event: PointerEvent) {
    view.stop();
    if (event.button === 1) return pan(event);
    if (event.button !== 0 || !studio.project) return;
    const [x, y] = place(event);
    const hit = hitAt(x, y);
    const at = edit.whole(Math.max(0, timeAt(x)));
    event.preventDefault();
    (document.activeElement as HTMLElement | null)?.blur?.();
    if ("track" in hit) studio.track = hit.track.id;
    else if (hit.kind === "lane" || hit.kind === "gap") studio.track = studio.tracks[laneAt(y)].id;

    if (hit.kind === "ruler") return drag(event, (x) => studio.playing ? (shownAt = Math.max(0, timeAt(x))) : studio.mark(snap(Math.max(0, timeAt(x)))), (x) => studio.go(snap(Math.max(0, timeAt(x)))), true);
    if (hit.kind === "range") return resizeRange(event, hit.side);
    if (hit.kind === "none") {
      studio.setRange(null);
      return;
    }
    if (hit.kind === "start" || hit.kind === "end") return trimClip(event, hit.clip, hit.kind);
    if (hit.kind === "fadeIn" || hit.kind === "fadeOut") return fade(event, hit.clip, hit.kind);
    const { line } = studio;
    if (hit.kind === "point" && line) return movePoint(event, hit.clip, line, hit.index);
    if (hit.kind === "line" && line) {
      const inside = edit.whole(timeAt(x) - hit.clip.start);
      const points: Line = [...hit.clip[line], [inside, edit.lineAt(hit.clip[line], inside, edit.LINES[line])] as [number, number]].sort((a, b) => a[0] - b[0]);
      studio.preview({ ...studio.project, tracks: edit.mapClips(studio.tracks, new Set([hit.clip.id]), (clip) => ({ ...clip, [line]: points })) });
      return movePoint(event, { ...hit.clip, [line]: points }, line, points.findIndex((point) => point[0] === inside));
    }
    if (hit.kind === "strip") return studio.clips.has(hit.clip.id) ? moveClips(event, hit.clip) : sweep(event, hit.clip);
    if (hit.kind === "gap") return sweep(event, null);

    // On the sound itself or next to it: a click puts the cursor there, a drag selects.
    const clip = "clip" in hit ? hit.clip : null;
    if (event.shiftKey) return select(event, studio.range && Math.abs(at - studio.range.from) < Math.abs(at - studio.range.to) ? studio.range.to : (studio.range?.from ?? studio.cursor), laneAt(y), true);
    select(event, at, laneAt(y), false, () => {
      if (clip && (event.ctrlKey || event.metaKey)) return toggle(clip);
      if (!clip) studio.setRange(null);
      else studio.pick([clip.id]);
      // The line goes there for the next cut, but a chosen clip is heard from its beginning.
      if (clip && !studio.playing) studio.put(at);
      else studio.go(at);
    });
  }

  function toggle(clip: Clip) {
    const ids = new Set(studio.clips);
    ids.has(clip.id) ? ids.delete(clip.id) : ids.add(clip.id);
    studio.pick(ids);
  }

  /** Moves the picture like a sheet of paper. */
  function pan(event: PointerEvent) {
    event.preventDefault();
    const node = over!;
    node.setPointerCapture(event.pointerId);
    let [x, y, at] = [event.clientX, event.clientY, event.timeStamp];
    let speed = 0;
    busy = true;
    cursorStyle = "grabbing";
    const move = (event: PointerEvent) => {
      const [across, passed] = [x - event.clientX, Math.max(1, event.timeStamp - at)];
      view.push(across);
      top = Math.min(deepest, Math.max(0, top + y - event.clientY));
      speed += (across / passed - speed) * Math.min(1, passed / 40);
      [x, y, at] = [event.clientX, event.clientY, event.timeStamp];
    };
    const end = (event: PointerEvent) => {
      node.removeEventListener("pointermove", move);
      busy = false;
      cursorStyle = "default";
      // Held still before letting go, it stays there.
      if (event.timeStamp - at < 60) view.coast(speed);
    };
    node.addEventListener("pointermove", move);
    node.addEventListener("lostpointercapture", end, { once: true });
  }

  /** Chooses whole clips, every one that the pointer passes. */
  function sweep(event: PointerEvent, clip: Clip | null) {
    const add = event.ctrlKey || event.metaKey || event.shiftKey;
    const [before, kept] = [studio.clips, add ? [...studio.clips] : []];
    const [x, y] = place(event);
    const [anchor, row] = [timeAt(x), laneAt(y)];
    drag(
      event,
      (x, y) => {
        const [from, to] = [anchor, timeAt(x)].sort((a, b) => a - b);
        const [first, last] = [row, Math.min(studio.tracks.length - 1, Math.max(0, laneAt(y)))].sort((a, b) => a - b);
        swept = { from, to, first, last };
        const passed = rows.slice(first, last + 1).flatMap((clips) => clips.filter((clip) => clip.start < to && edit.endOf(clip) > from).map((clip) => clip.id));
        const ids = new Set([...kept, ...passed]);
        if (studio.range || ids.size !== studio.clips.size || [...ids].some((id) => !studio.clips.has(id))) studio.pick(ids);
      },
      (x, _y, moved) => {
        if (moved) return;
        if (clip) return add ? toggle(clip) : studio.pick([clip.id]);
        studio.setRange(null);
        studio.go(edit.whole(Math.max(0, timeAt(x))));
      },
      false,
      () => studio.pick(before),
    );
  }

  /**
   * Follows the pointer until it is let go. `move` also runs while the picture scrolls because the
   * pointer waits at its edge. Escape takes everything back.
   */
  function drag(start: PointerEvent, move: (x: number, y: number, event: PointerEvent) => void, end: (x: number, y: number, moved: boolean) => void, atOnce = false, cancel?: () => void) {
    const node = over!;
    node.setPointerCapture(start.pointerId);
    let last = start;
    let moved = atOnce;
    busy = true;
    const step = () => {
      if (moved) move(...place(last), last);
    };
    const onmove = (event: PointerEvent) => {
      if (!moved && Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) < 4) return;
      moved = true;
      last = event;
      step();
    };
    const waiting = animate((passed) => {
      if (!moved) return true;
      const [x, y] = place(last);
      // The farther out, the faster.
      const past = (by: number) => Math.min(3, Math.max(0, by / 24)) * 0.7 * passed;
      const [across, down] = [past(x - view.width + 24) - (view.from > 0 ? past(24 - x) : 0), past(y - view.height + 18) - (y > RULER / 2 ? past(RULER + 14 - y) : 0)];
      if (across) view.push(across);
      if (deepest && down) top = Math.min(deepest, Math.max(0, top + down));
      if (across || (deepest && down)) step();
      return true;
    });
    const stop = () => {
      waiting();
      node.removeEventListener("pointermove", onmove);
      node.removeEventListener("pointerup", onup);
      node.removeEventListener("pointercancel", oncancel);
      removeEventListener("keydown", onkey, true);
      if (node.hasPointerCapture(start.pointerId)) node.releasePointerCapture(start.pointerId);
      busy = false;
      guide = null;
      extra = false;
      lifted = new Set();
      swept = null;
    };
    const onup = () => {
      const [x, y] = place(last);
      stop();
      end(x, y, moved);
      guide = null;
    };
    const oncancel = () => {
      stop();
      cancel?.();
    };
    const onkey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      oncancel();
    };
    node.addEventListener("pointermove", onmove);
    node.addEventListener("pointerup", onup);
    node.addEventListener("pointercancel", oncancel);
    addEventListener("keydown", onkey, true);
    abort = oncancel;
    if (atOnce) step();
  }
  let abort: () => void = () => {};

  function select(event: PointerEvent, anchor: number, from: number, atOnce: boolean, click?: () => void) {
    const start = atOnce ? anchor : snap(anchor);
    const before = studio.range;
    drag(
      event,
      (x, y) => {
        const at = snap(Math.max(0, timeAt(x)));
        const [first, last] = [from, Math.min(studio.tracks.length - 1, Math.max(0, laneAt(y)))].sort((a, b) => a - b);
        studio.setRange({ from: Math.min(start, at), to: Math.max(start, at), tracks: new Set(studio.tracks.slice(first, last + 1).map((track) => track.id)) });
      },
      (_x, _y, moved) => {
        if (!moved) return click?.();
        if (studio.range) studio.go(studio.range.from);
      },
      atOnce,
      () => (studio.range = before),
    );
  }

  function resizeRange(event: PointerEvent, side: "from" | "to") {
    const before = studio.range!;
    const fixed = side === "from" ? before.to : before.from;
    drag(
      event,
      (x) => {
        const at = snap(Math.max(0, timeAt(x)));
        studio.range = { ...before, from: Math.min(at, fixed), to: Math.max(at, fixed) };
      },
      (_x, _y, moved) => moved && studio.range && studio.go(studio.range.from),
      false,
      () => (studio.range = before),
    );
  }

  function trimClip(event: PointerEvent, clip: Clip, side: "start" | "end") {
    if (!studio.clips.has(clip.id)) studio.select([clip.id]);
    const ids = new Set([clip.id]);
    const duration = studio.media.get(clip.media)?.duration ?? Infinity;
    const base = studio.base;
    drag(
      event,
      (x) => {
        const at = snap(Math.max(0, timeAt(x)), ids);
        const next = side === "start" ? edit.trim(clip, at, edit.endOf(clip), duration) : edit.trim(clip, clip.start, at, duration);
        studio.preview({ ...base, tracks: edit.mapClips(base.tracks, ids, () => next) });
      },
      (_x, _y, moved) => {
        if (!moved) return;
        studio.preview({ ...studio.project!, tracks: edit.settle(studio.tracks, ids, studio.makeTrack) });
        studio.settle();
      },
      false,
      () => studio.settle(false),
    );
  }

  function fade(event: PointerEvent, clip: Clip, which: "fadeIn" | "fadeOut") {
    if (!studio.clips.has(clip.id)) studio.select([clip.id]);
    const base = studio.base;
    drag(
      event,
      (x) => {
        const inside = which === "fadeIn" ? timeAt(x) - clip.start : edit.endOf(clip) - timeAt(x);
        const most = clip.length - (which === "fadeIn" ? clip.fadeOut : clip.fadeIn);
        const length = edit.whole(Math.min(most, Math.max(0, inside)));
        studio.preview({ ...base, tracks: edit.mapClips(base.tracks, new Set([clip.id]), (old) => ({ ...old, [which]: length < 4 / view.scale ? 0 : length })) }, true);
      },
      (_x, _y, moved) => moved && studio.settle(),
      false,
      () => studio.settle(false),
    );
  }

  function movePoint(event: PointerEvent, clip: Clip, line: edit.LineName, index: number) {
    const base = studio.project!;
    const before = clip[line][index - 1]?.[0] ?? 0;
    const after = clip[line][index + 1]?.[0] ?? clip.length;
    const row = studio.tracks.findIndex((track) => track.clips.some((other) => other.id === clip.id));
    drag(
      event,
      (x, y) => {
        const at = edit.whole(Math.min(after, Math.max(before, timeAt(x) - clip.start)));
        const points = clip[line].with(index, [at, valueFrom(line, y - yOf(row) - 2)]);
        studio.preview({ ...base, tracks: edit.mapClips(base.tracks, new Set([clip.id]), (old) => ({ ...old, [line]: points })) }, true);
      },
      () => studio.settle(),
      false,
      () => studio.settle(false),
    );
  }

  function moveClips(event: PointerEvent, clip: Clip) {
    const add = event.ctrlKey || event.metaKey || event.shiftKey;
    cursorStyle = "grabbing";
    const ids = new Set(studio.clips);
    const base = studio.base;
    const home = base.tracks.findIndex((track) => track.clips.some((other) => other.id === clip.id));
    const taken = base.tracks.map((track) => track.clips.filter((other) => ids.has(other.id)));
    const used = taken.flatMap((clips, index) => (clips.length ? [index] : []));
    const first = Math.min(...taken.flat().map((other) => other.start));
    const rest = base.tracks.map((track) => ({ ...track, clips: edit.unblend(track.clips, ids) }));
    const fresh = studio.makeTrack();
    const grabbed = timeAt(place(event)[0]) - clip.start;
    const piece = studio.piece();
    const beats = studio.grid && studio.tempo ? pulse.of(clip.media) : null;
    const handles = [0, clip.length, (beats && firstBeatIn(clip, beats)) ?? 0];
    drag(
      event,
      (x, y, now) => {
        if (isOutside(now) && piece) {
          abort();
          void dragOut(studio.flush().then(() => call("studio_share", { clips: piece })).then((path) => [path]));
          return;
        }
        lifted = ids;
        extra = true;
        const wanted = Math.max(clip.start - first, timeAt(x) - grabbed);
        // The start, the end or a beat, whichever is closest to something.
        let nearest: { start: number; mark: number } | null = null;
        for (const inside of handles) {
          const start = snap(wanted + inside, ids) - inside;
          if (guide !== null && (!nearest || Math.abs(start - wanted) < Math.abs(nearest.start - wanted))) nearest = { start, mark: guide };
        }
        guide = nearest?.mark ?? null;
        const start = nearest?.start ?? edit.whole(wanted);
        const by = Math.max(-first, start - clip.start);
        const down = Math.min(base.tracks.length - Math.max(...used), Math.max(-Math.min(...used), laneAt(y) - home));
        const tracks = [...rest, fresh].map((track, index) => {
          const moved = (taken[index - down] ?? []).map((other) => {
            const plain = rest[index - down].clips.find((item) => item.id === other.id)!;
            return { ...plain, start: Math.max(0, edit.whole(other.start + by)) };
          });
          const stay = track.clips.filter((other) => !ids.has(other.id));
          return moved.length || stay.length !== track.clips.length ? { ...track, clips: [...stay, ...moved] } : track;
        });
        if (!tracks.at(-1)!.clips.length) tracks.pop();
        else extra = false;
        studio.preview({ ...base, tracks });
      },
      (_x, _y, moved) => {
        cursorStyle = "grab";
        if (!moved) return add ? toggle(clip) : studio.pick([clip.id]);
        studio.preview({ ...studio.project!, tracks: edit.settle(studio.tracks, ids, studio.makeTrack) });
        studio.settle();
        studio.track = studio.tracks.find((track) => track.clips.some((other) => other.id === clip.id))?.id ?? studio.track;
      },
      false,
      () => studio.settle(false),
    );
  }

  function twice(event: MouseEvent) {
    const [x, y] = place(event);
    const hit = hitAt(x, y);
    const { line } = studio;
    if (hit.kind === "point" && line) {
      studio.setTracks(edit.mapClips(studio.tracks, new Set([hit.clip.id]), (clip) => ({ ...clip, [line]: clip[line].toSpliced(hit.index, 1) })));
    } else if (hit.kind === "body" || hit.kind === "strip") {
      studio.setRange({ from: hit.clip.start, to: edit.endOf(hit.clip), tracks: new Set([hit.track.id]) });
    }
  }

  function context(event: MouseEvent) {
    const [x, y] = place(event);
    const hit = hitAt(x, y);
    const at = edit.whole(Math.max(0, timeAt(x)));
    if (hit.kind === "ruler" || !studio.project) return;
    const clip = "clip" in hit ? hit.clip : null;
    const { range } = studio;
    const track = studio.tracks[laneAt(y)];
    if (track) studio.track = track.id;
    const inRange = range && track && range.tracks.has(track.id) && at >= range.from && at <= range.to;
    if (!inRange) {
      if (clip && !studio.clips.has(clip.id)) studio.pick([clip.id]);
      else if (!clip) studio.setRange(null);
      if (!studio.playing) studio.put(at);
    }
    openMenu(event, () => menu(at, clip), true);
  }

  /** Moves up and down. A wheel does it in jumps, which are smoothed. */
  let goal = 0;
  let sliding = () => {};
  function slide(by: number, smooth: boolean) {
    sliding();
    goal = Math.min(deepest, Math.max(0, (smooth ? goal : top) + by));
    if (!smooth || isStill()) return void (top = goal);
    sliding = animate((passed) => {
      top += (goal - top) * (1 - Math.exp(-passed / 65));
      if (Math.abs(goal - top) > 0.3) return true;
      top = goal;
      return false;
    });
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    const by = event.deltaMode === 1 ? 30 : 1;
    // A wheel jumps, while a touchpad sends many small steps and slows down by itself.
    const jumps = event.deltaMode !== 0 || (!event.deltaX && Math.abs(event.deltaY) >= 60);
    if (event.ctrlKey || event.metaKey) return view.zoom(Math.exp((-event.deltaY * by) / 420), place(event)[0], jumps);
    const sideways = event.shiftKey ? event.deltaY + event.deltaX : event.deltaX;
    if (sideways) view.push(sideways * by, jumps);
    if (event.shiftKey || !event.deltaY) return;
    // Where there is nothing below, the wheel moves through time instead.
    if (deepest) slide(event.deltaY * by, jumps);
    else view.push(event.deltaY * by, jumps);
  }

  function size(node: HTMLElement) {
    const watcher = new ResizeObserver(() => {
      [view.width, view.height] = [node.clientWidth, node.clientHeight];
      if (view.whole) view.fit();
      // Still in this frame, so that nothing flickers while the side panel slides.
      flushSync();
      paintNow(scene);
      paintNow(marks);
    });
    watcher.observe(node);
    return () => watcher.disconnect();
  }

  /** Where something from the side panel or from another program would land. */
  const carriedTo = $derived.by(() => {
    const { carried } = studio;
    if (!carried || !over) return null;
    const box = over.getBoundingClientRect();
    const [x, y] = [carried.x - box.left, carried.y - box.top];
    if (x < -180 || y < 0 || x > box.width || y > box.height) return null;
    const row = Math.min(studio.tracks.length, Math.max(0, laneAt(Math.max(RULER, y))));
    return { lane: row, at: Math.max(0, timeAt(Math.max(0, x))) };
  });
  $effect(() => {
    extra = !!carriedTo && carriedTo.lane >= studio.tracks.length;
  });

  /** For whoever ends the carrying. */
  export function target(): { at: number; track: Id | null } | null {
    return carriedTo && { at: snapQuietly(carriedTo.at), track: studio.tracks[carriedTo.lane]?.id ?? null };
  }
  function snapQuietly(at: number) {
    const result = snap(at);
    guide = null;
    return result;
  }
</script>

<div class="timeline" dir="ltr">
  <div class="mini">
    <div class="corner"></div>
    <Overview at={shownAt} onwheel={wheel} />
  </div>
  <div class="body">
    <div class="heads" style:padding-top="{RULER}px" onwheel={wheel}>
      <div class="view">
        <div class="list" style:transform="translateY({-top}px)" style:gap="{GAP}px">
          {#each studio.tracks as track, index (track.id)}<TrackHead {track} {index} height={lane} />{/each}
          {#if studio.project}
            <button class="more" onclick={() => studio.addTrack()}>{t("studio.addTrack")}</button>
          {/if}
        </div>
      </div>
    </div>
    <div class="lanes" id="lanes" {@attach size}>
      <canvas bind:this={canvas} aria-hidden="true"></canvas>
      <!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role -->
      <canvas
        bind:this={over}
        role="application"
        aria-label={t("studio.timeline")}
        style:cursor={cursorStyle}
        onpointerdown={down}
        onpointermove={hover}
        onpointerleave={() => ((hovered = null), (studio.pointed = null))}
        onmousedown={(event) => event.button === 1 && event.preventDefault()}
        ondblclick={twice}
        oncontextmenu={context}
        onwheel={wheel}
      ></canvas>
      <Spots {top} {lane} />
      <Cursor at={shownAt} />
    </div>
  </div>
</div>

<style>
  .timeline {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .mini {
    display: flex;
    flex: none;
    margin: 0 14px 8px 0;
  }
  .corner {
    flex: none;
    width: 172px;
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .heads {
    flex: none;
    display: flex;
    width: 172px;
  }
  .view {
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }
  .list {
    display: flex;
    flex-direction: column;
  }
  .more {
    height: 40px;
    padding: 0 14px;
    border-radius: 12px;
    color: var(--faint);
    font-weight: 600;
    font-size: 13px;
  }
  .more:hover {
    color: var(--text);
    background: var(--pane);
  }
  .lanes {
    position: relative;
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
  .lanes canvas {
    position: absolute;
    inset: 0;
    touch-action: none;
  }
</style>
