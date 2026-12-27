<script lang="ts">
  // The tracks and everything that is done on them with the pointer.
  import { onDestroy, onMount } from "svelte";
  import type { Clip, Id, Track } from "../lib/api";
  import { call } from "../lib/bridge";
  import { dragOut, isOutside } from "../lib/drag";
  import { t } from "../lib/i18n.svelte";
  import { openMenu, type MenuItem } from "../lib/menu.svelte";
  import { paint } from "../lib/palette";
  import { GAP, RULER, STRIP, TOP_LEVEL, drawClip, drawOverview, drawRuler, prepare, readTheme } from "./draw";
  import * as edit from "./edit";
  import { studio } from "./studio.svelte";
  import TrackHead from "./TrackHead.svelte";
  import { waves } from "./waves.svelte";

  let { menu }: { menu: (at: number, clip: Clip | null) => MenuItem[] } = $props();

  let canvas = $state<HTMLCanvasElement | null>(null);
  let over = $state<HTMLCanvasElement | null>(null);
  let mini = $state<HTMLCanvasElement | null>(null);
  let miniWidth = $state(600);
  /** Pixels scrolled down. */
  let top = $state(0);
  let hovered = $state<Id | null>(null);
  let cursorStyle = $state("default");
  /** A moment that something snapped to. */
  let guide = $state<number | null>(null);
  let lifted = $state.raw<Set<Id>>(new Set());
  /** A track that is about to be made for what is dragged below the last one. */
  let extra = $state(false);

  const count = $derived(studio.tracks.length + (extra ? 1 : 0));
  const lane = $derived(Math.min(190, Math.max(84, (studio.height - RULER - 52) / Math.max(1, studio.tracks.length) - GAP)));
  const content = $derived(count * (lane + GAP) + 48);
  const deepest = $derived(Math.max(0, content - (studio.height - RULER)));
  $effect(() => {
    if (top > deepest) top = deepest;
  });

  const xOf = (at: number) => (at - studio.from) * studio.scale;
  const yOf = (index: number) => RULER + index * (lane + GAP) - top;
  const timeAt = (x: number) => studio.from + x / studio.scale;
  const laneAt = (y: number) => Math.floor((y - RULER + top) / (lane + GAP));
  const nameOf = (clip: Clip) => clip.name || studio.media.get(clip.media)?.name || "";

  // Painting

  let themeVersion = $state(0);
  onMount(() => {
    const watcher = new MutationObserver(() => themeVersion++);
    watcher.observe(document.documentElement, { attributeFilter: ["data-theme", "style"] });
    document.fonts.ready.then(() => themeVersion++);
    return () => watcher.disconnect();
  });
  const theme = $derived.by(() => (void themeVersion, readTheme()));

  /** Paints once a frame, however much changes. What came last wins. */
  function painter() {
    let latest = () => {};
    let frame = 0;
    onDestroy(() => cancelAnimationFrame(frame));
    return (paint: () => void) => {
      latest = paint;
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        latest();
      });
    };
  }
  const paintClips = painter();
  const paintOver = painter();
  const paintMini = painter();

  $effect(() => {
    const { tracks, clips, from, scale, width, height, lines } = studio;
    void waves.version;
    const solo = tracks.some((track) => track.solo);
    const node = canvas;
    const [look, currentTheme, rows, h, scrolled, taken, id] = [theme, theme, lane, hovered, top, lifted, studio.track];
    if (!node) return;
    void scrolled;
    const paintAll = () => {
      const context = prepare(node, width, height);
      context.save();
      context.beginPath();
      context.rect(0, RULER, width, height - RULER);
      context.clip();
      const view = { from, scale, width };
      for (let index = 0; index < count; index++) {
        const y = yOf(index);
        if (y > height || y + rows < RULER) continue;
        const track = tracks[index] as Track | undefined;
        context.globalAlpha = track ? 1 : 0.6;
        context.fillStyle = track?.id === id && tracks.length > 1 ? look.hover : look.lane;
        context.beginPath();
        context.roundRect(-20, y, width + 40, rows, 0);
        context.fill();
        context.globalAlpha = 1;
      }
      const later: (() => void)[] = [];
      tracks.forEach((track, index) => {
        const y = yOf(index);
        if (y > height || y + rows < RULER) return;
        const silent = track.muted || (solo && !track.solo);
        for (const clip of [...track.clips].sort((a, b) => a.start - b.start)) {
          const isLifted = taken.has(clip.id);
          const one = () =>
            drawClip(context, currentTheme, clip, nameOf(clip), { color: paint(track.color), selected: clips.has(clip.id), hovered: h === clip.id, silent, lifted: isLifted, lines }, view, y + 2, rows - 4);
          if (isLifted) later.push(one);
          else one();
        }
      });
      later.forEach((one) => one());
      context.restore();
      drawRuler(context, currentTheme, from, scale, width);
    };
    paintClips(paintAll);
  });

  /** The cursor while playing: between two reports it goes on by the clock. */
  let shownAt = $state(0);
  let report = { position: 0, at: 0 };
  $effect(() => {
    const { playing } = studio;
    if (playing) report = { position: playing.position, at: performance.now() };
  });
  const moving = $derived(!!studio.playing && !studio.playing.paused);
  $effect(() => {
    if (!moving) shownAt = studio.playing?.position ?? studio.cursor;
  });
  $effect(() => {
    if (!moving) return;
    let frame = 0;
    let shown = report.position;
    let last = performance.now();
    const move = () => {
      const now = performance.now();
      const real = report.position + (now - report.at) / 1000;
      shown += (now - last) / 1000;
      last = now;
      shown = Math.abs(real - shown) > 0.12 ? real : shown + (real - shown) * 0.08;
      shownAt = shown;
      follow(shown);
      frame = requestAnimationFrame(move);
    };
    move();
    return () => cancelAnimationFrame(frame);
  });

  function follow(at: number) {
    if (busy) return;
    const x = xOf(at);
    if (x > studio.width - 24 && x < studio.width + 200) studio.scroll(at - (studio.width * 0.12) / studio.scale);
  }

  // Playing that ended by itself.
  let wasPlaying = false;
  $effect(() => {
    const now = !!studio.playing;
    if (wasPlaying && !now) studio.ended();
    wasPlaying = now;
  });

  $effect(() => {
    const { range, tracks, width, height, carried, recording } = studio;
    void [studio.from, studio.scale, top, lane];
    const at = shownAt;
    const [look, snapped, node, target] = [theme, guide, over, carriedTo];
    if (!node) return;
    const paintAll = () => {
      const context = prepare(node, width, height);
      context.save();
      context.beginPath();
      context.rect(0, RULER, width, height - RULER);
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
      if (carried && target) {
        const y = yOf(target.lane);
        const w = Math.max(40, (carried.duration ?? 2) * studio.scale);
        context.globalAlpha = 0.75;
        context.fillStyle = carried.color;
        context.beginPath();
        context.roundRect(xOf(target.at), y + 2, w, lane - 4, 9);
        context.fill();
        context.globalAlpha = 1;
      }
      if (recording) {
        const x = xOf(recording.at);
        context.fillStyle = "#ff7d68";
        context.globalAlpha = 0.35;
        context.fillRect(x, RULER, ((performance.now() - recording.since) / 1000) * studio.scale, height);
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
      const x = xOf(at);
      if (x >= -8 && x <= width + 8) {
        context.fillStyle = look.text;
        context.fillRect(x - 0.75, RULER - 8, 1.5, height);
        context.beginPath();
        context.moveTo(x - 6, RULER - 16);
        context.lineTo(x + 6, RULER - 16);
        context.lineTo(x + 6, RULER - 9);
        context.lineTo(x, RULER - 3);
        context.lineTo(x - 6, RULER - 9);
        context.closePath();
        context.fill();
      }
    };
    paintOver(paintAll);
  });

  // While recording, the picture grows by itself.
  $effect(() => {
    if (!studio.recording) return;
    const timer = setInterval(() => (studio.recording = studio.recording && { ...studio.recording }), 60);
    return () => clearInterval(timer);
  });

  const MINI = 34;
  const whole = $derived(Math.max(studio.length, studio.from + studio.width / studio.scale, 1));
  $effect(() => {
    void waves.version;
    const node = mini;
    const tracks = studio.tracks.map((track) => ({ color: paint(track.color), clips: track.clips }));
    const [width, length] = [miniWidth, whole];
    if (!node) return;
    paintMini(() => drawOverview(prepare(node, width, MINI), tracks, length, width, MINI));
  });

  // Pointer

  type Hit =
    | { kind: "ruler" | "lane" | "none" }
    | { kind: "range"; side: "from" | "to" }
    | { kind: "body" | "strip" | "start" | "end" | "fadeIn" | "fadeOut" | "line"; clip: Clip; track: Track }
    | { kind: "point"; clip: Clip; track: Track; index: number };

  const CURSORS: Record<Hit["kind"], string> = {
    ruler: "default", lane: "text", none: "default", range: "ew-resize", body: "text", strip: "grab", start: "ew-resize", end: "ew-resize",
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
    // The last one drawn lies on top.
    const clip = [...track.clips].sort((a, b) => b.start - a.start).find((clip) => x >= xOf(clip.start) - 3 && x <= xOf(edit.endOf(clip)) + 3);
    if (!clip) return { kind: "lane" };
    const [left, right] = [xOf(clip.start), xOf(edit.endOf(clip))];
    const long = right - left;
    if (studio.lines) {
      const index = clip.points.findIndex(([at, level]) => Math.hypot(x - left - at * studio.scale, inside + yOffset - levelY(level)) < 9);
      if (index >= 0) return { kind: "point", clip, track, index };
    }
    const grip = Math.min(7, long / 5);
    if (!studio.lines && long > 44 && (studio.clips.has(clip.id) || hovered === clip.id)) {
      const near = (at: number) => Math.hypot(x - Math.min(Math.max(at, left + 9), right - 10), inside - STRIP - 8) < 8;
      if (near(left + clip.fadeIn * studio.scale)) return { kind: "fadeIn", clip, track };
      if (near(right - clip.fadeOut * studio.scale)) return { kind: "fadeOut", clip, track };
    }
    if (x < left + grip) return { kind: "start", clip, track };
    if (x > right - grip) return { kind: "end", clip, track };
    if (inside < STRIP) return { kind: "strip", clip, track };
    return { kind: studio.lines ? "line" : "body", clip, track };
  }

  // Heights of the volume line inside a clip, counted from the clip's own top.
  const yOffset = 0;
  const levelY = (level: number) => STRIP + 5 + (1 - Math.min(TOP_LEVEL, level) / TOP_LEVEL) * (lane - 4 - STRIP - 10);
  const levelFrom = (inside: number) => {
    const level = (1 - (inside - STRIP - 5) / (lane - 4 - STRIP - 10)) * TOP_LEVEL;
    return Math.abs(level - 1) < 0.05 ? 1 : Math.min(TOP_LEVEL, Math.max(0, level));
  };

  /** Pulls a moment towards edges and the cursor. */
  function snap(at: number, except: Set<Id> = new Set(), others: number[] = []): number {
    const near = 8 / studio.scale;
    let best: number | null = null;
    const marks = [0, studio.cursor, ...others];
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
    cursorStyle = CURSORS[hit.kind];
    hovered = "clip" in hit ? hit.clip.id : null;
  }

  function down(event: PointerEvent) {
    if (event.button !== 0 || !studio.project) return;
    const [x, y] = place(event);
    const hit = hitAt(x, y);
    const at = edit.whole(Math.max(0, timeAt(x)));
    event.preventDefault();
    (document.activeElement as HTMLElement | null)?.blur?.();
    if ("track" in hit) studio.track = hit.track.id;
    else if (hit.kind === "lane") studio.track = studio.tracks[laneAt(y)].id;

    if (hit.kind === "ruler") return drag(event, (x) => studio.playing ? (shownAt = Math.max(0, timeAt(x))) : (studio.cursor = snap(Math.max(0, timeAt(x)))), (x) => studio.go(snap(Math.max(0, timeAt(x)))), true);
    if (hit.kind === "range") return resizeRange(event, hit.side);
    if (hit.kind === "none") {
      studio.setRange(null);
      return;
    }
    if (hit.kind === "start" || hit.kind === "end") return trimClip(event, hit.clip, hit.kind);
    if (hit.kind === "fadeIn" || hit.kind === "fadeOut") return fade(event, hit.clip, hit.kind);
    if (hit.kind === "point") return movePoint(event, hit.clip, hit.index);
    if (hit.kind === "line") {
      const inside = edit.whole(timeAt(x) - hit.clip.start);
      const points: Clip["points"] = [...hit.clip.points, [inside, edit.lineAt(hit.clip.points, inside)] as [number, number]].sort((a, b) => a[0] - b[0]);
      studio.preview({ ...studio.project, tracks: edit.mapClips(studio.tracks, new Set([hit.clip.id]), (clip) => ({ ...clip, points })) });
      return movePoint(event, { ...hit.clip, points }, points.findIndex((point) => point[0] === inside));
    }
    if (hit.kind === "strip") return moveClips(event, hit.clip);

    // On the sound itself or next to it: a click puts the cursor there, a drag selects.
    const clip = "clip" in hit ? hit.clip : null;
    if (event.shiftKey) return select(event, studio.range && Math.abs(at - studio.range.from) < Math.abs(at - studio.range.to) ? studio.range.to : (studio.range?.from ?? studio.cursor), laneAt(y), true);
    select(event, at, laneAt(y), false, () => {
      if (clip && (event.ctrlKey || event.metaKey)) return toggle(clip);
      clip ? studio.select([clip.id]) : studio.setRange(null);
      studio.go(at);
    });
  }

  function toggle(clip: Clip) {
    const ids = new Set(studio.clips);
    ids.has(clip.id) ? ids.delete(clip.id) : ids.add(clip.id);
    studio.select(ids);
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
    const timer = setInterval(() => {
      const [x, y] = place(last);
      const by = x > studio.width - 12 ? 14 : x < 12 && studio.from > 0 ? -14 : 0;
      if (moved && by) {
        studio.from = Math.max(0, studio.from + by / studio.scale);
        step();
      }
      if (moved && deepest && y > studio.height - 14) top = Math.min(deepest, top + 8);
      if (moved && deepest && y > RULER && y < RULER + 14) top = Math.max(0, top - 8);
    }, 16);
    const stop = () => {
      clearInterval(timer);
      node.removeEventListener("pointermove", onmove);
      node.removeEventListener("pointerup", onup);
      node.removeEventListener("pointercancel", oncancel);
      removeEventListener("keydown", onkey, true);
      if (node.hasPointerCapture(start.pointerId)) node.releasePointerCapture(start.pointerId);
      busy = false;
      guide = null;
      extra = false;
      lifted = new Set();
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
        studio.preview({ ...base, tracks: edit.mapClips(base.tracks, new Set([clip.id]), (old) => ({ ...old, [which]: length < 4 / studio.scale ? 0 : length })) }, true);
      },
      (_x, _y, moved) => moved && studio.settle(),
      false,
      () => studio.settle(false),
    );
  }

  function movePoint(event: PointerEvent, clip: Clip, index: number) {
    const base = studio.project!;
    const before = clip.points[index - 1]?.[0] ?? 0;
    const after = clip.points[index + 1]?.[0] ?? clip.length;
    const row = studio.tracks.findIndex((track) => track.clips.some((other) => other.id === clip.id));
    drag(
      event,
      (x, y) => {
        const at = edit.whole(Math.min(after, Math.max(before, timeAt(x) - clip.start)));
        const points = clip.points.with(index, [at, levelFrom(y - yOf(row) - 2)]);
        studio.preview({ ...base, tracks: edit.mapClips(base.tracks, new Set([clip.id]), (old) => ({ ...old, points })) }, true);
      },
      () => studio.settle(),
      false,
      () => studio.settle(false),
    );
  }

  function moveClips(event: PointerEvent, clip: Clip) {
    const add = event.ctrlKey || event.metaKey || event.shiftKey;
    const was = studio.clips.has(clip.id);
    if (!was) studio.select(add ? [...studio.clips, clip.id] : [clip.id]);
    else studio.range = null;
    const ids = new Set(studio.clips);
    const base = studio.base;
    const home = base.tracks.findIndex((track) => track.clips.some((other) => other.id === clip.id));
    const rows = base.tracks.map((track) => track.clips.filter((other) => ids.has(other.id)));
    const used = rows.flatMap((clips, index) => (clips.length ? [index] : []));
    const first = Math.min(...rows.flat().map((other) => other.start));
    const rest = base.tracks.map((track) => ({ ...track, clips: edit.unblend(track.clips, ids) }));
    const fresh = studio.makeTrack();
    const grabbed = timeAt(place(event)[0]) - clip.start;
    const piece = studio.piece();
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
        // Whichever end is closer to something decides.
        const byStart = snap(wanted, ids);
        const startMark = guide;
        const byEnd = snap(wanted + clip.length, ids) - clip.length;
        const useStart = startMark !== null && (guide === null || Math.abs(byStart - wanted) <= Math.abs(byEnd - wanted));
        const start = useStart ? ((guide = startMark), byStart) : guide !== null ? byEnd : edit.whole(wanted);
        const by = Math.max(-first, start - clip.start);
        const down = Math.min(base.tracks.length - Math.max(...used), Math.max(-Math.min(...used), laneAt(y) - home));
        const tracks = [...rest, fresh].map((track, index) => {
          const moved = (rows[index - down] ?? []).map((other) => {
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
        if (!moved) {
          if (was && add) toggle(clip);
          else if (!add) studio.select([clip.id]);
          return;
        }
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
    if (hit.kind === "point") {
      studio.setTracks(edit.mapClips(studio.tracks, new Set([hit.clip.id]), (clip) => ({ ...clip, points: clip.points.toSpliced(hit.index, 1) })));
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
      if (clip && !studio.clips.has(clip.id)) studio.select([clip.id]);
      else if (!clip) studio.setRange(null);
      if (!studio.playing) studio.cursor = at;
    }
    openMenu(event, () => menu(at, clip), true);
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    const by = event.deltaMode === 1 ? 30 : 1;
    if (event.ctrlKey || event.metaKey) return studio.zoom(Math.exp((-event.deltaY * by) / 420), place(event)[0]);
    const sideways = event.shiftKey ? event.deltaY + event.deltaX : event.deltaX;
    if (sideways) studio.scroll(studio.from + (sideways * by) / studio.scale);
    if (event.shiftKey || !event.deltaY) return;
    // Where there is nothing below, the wheel moves through time instead.
    if (deepest) top = Math.min(deepest, Math.max(0, top + event.deltaY * by));
    else studio.scroll(studio.from + (event.deltaY * by) / studio.scale);
  }

  function size(node: HTMLElement) {
    const watcher = new ResizeObserver(() => {
      const fits = studio.scale <= studio.least * 1.01 || studio.width === 800;
      studio.width = node.clientWidth;
      studio.height = node.clientHeight;
      if (fits || !studio.project) studio.fit();
    });
    watcher.observe(node);
    return () => watcher.disconnect();
  }

  // The strip with everything, which is also the scroll bar.
  function scrub(event: PointerEvent) {
    const node = event.currentTarget as HTMLElement;
    const box = node.getBoundingClientRect();
    const seen = studio.width / studio.scale;
    const at = (event.clientX - box.left) / box.width * whole;
    const inside = at >= studio.from && at <= studio.from + seen;
    const hold = inside ? at - studio.from : seen / 2;
    const length = whole;
    const move = (event: PointerEvent) => studio.scroll(((event.clientX - box.left) / box.width) * length - hold);
    move(event);
    node.setPointerCapture(event.pointerId);
    node.addEventListener("pointermove", move);
    node.addEventListener("lostpointercapture", () => node.removeEventListener("pointermove", move), { once: true });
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
    <div class="strip" role="scrollbar" aria-controls="lanes" aria-valuenow={Math.round(studio.from)} aria-label={t("studio.overview")} tabindex="-1" bind:clientWidth={miniWidth} onpointerdown={scrub}>
      <canvas bind:this={mini} aria-hidden="true"></canvas>
      <span class={["window", { all: studio.from < 0.001 && studio.width / studio.scale >= whole - 0.001 }]} style:left="{(studio.from / whole) * 100}%" style:width="{Math.min(100, (studio.width / studio.scale / whole) * 100)}%"></span>
      <i style:left="{(shownAt / whole) * 100}%"></i>
    </div>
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
        onpointerleave={() => (hovered = null)}
        ondblclick={twice}
        oncontextmenu={context}
        onwheel={wheel}
      ></canvas>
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
  .strip {
    position: relative;
    flex: 1;
    height: 34px;
    min-width: 0;
    border-radius: 9px;
    background: var(--pane);
    overflow: hidden;
    outline: none;
  }
  .strip canvas {
    opacity: 0.8;
  }
  .window {
    position: absolute;
    inset-block: 0;
    min-width: 8px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--text) 9%, transparent);
    box-shadow: inset 0 0 0 1.5px var(--faint);
  }
  .window.all {
    display: none;
  }
  .strip i {
    position: absolute;
    inset-block: 0;
    width: 1.5px;
    background: var(--text);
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
