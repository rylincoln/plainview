// A transcript as the viewer shows it: lines on the shared timeline, the line
// being said, and search.

import type { Line, SyncResult, TrackProgress } from "./api";
import { type Camera, timelineAt } from "./timeline";

/** A line with its place on the timeline, in seconds. */
export interface Placed extends Line {
  start: number;
  stop: number;
}

/** The lines placed on the timeline by the camera their transcript was made from. */
export function placed(lines: Line[], cam: Camera): Placed[] {
  return lines.map((line) => ({
    ...line,
    start: timelineAt(cam, line.start_s),
    stop: timelineAt(cam, line.end_s),
  }));
}

/**
 * The lines picked by a click on the line at `to` after one at `anchor`
 * with shift held: those two and all between, by their first words.
 */
export function picked(lines: Line[], anchor: number, to: number): number[] {
  const at = (first: number) => lines.findIndex((l) => l.first === first);
  const [a, b] = [at(anchor), at(to)];
  if (b < 0) return [];
  if (a < 0) return [to];
  return lines.slice(Math.min(a, b), Math.max(a, b) + 1).map((l) => l.first);
}

/** Whether the reviewer has corrected or labelled any of the lines. */
export function hasWork(lines: Line[]): boolean {
  return lines.some((l) => l.edited || l.speaker !== null);
}

/**
 * The line to show as current at timeline time T: the one being said, or
 * else the last one that was. -1 before the first line begins.
 */
export function lineAt(lines: Placed[], T: number): number {
  let lo = 0;
  let hi = lines.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].start <= T) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/** Text as it is compared in a search: no case, no accents, single spaces. */
export function fold(text: string): string {
  return text
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase()
    .replace(/\s+/g, " ")
    .trim();
}

/** The lines that contain `query`, by index. None for an empty query. */
export function matches(lines: Line[], query: string): number[] {
  const wanted = fold(query);
  if (!wanted) return [];
  const found: number[] = [];
  lines.forEach((line, i) => {
    if (fold(line.text).includes(wanted)) found.push(i);
  });
  return found;
}

/**
 * The video whose transcript covers what `listenId` hears: cameras that
 * carry the same recording share one transcript. Null if there is none yet.
 */
export function transcribedFor(
  sync: SyncResult | null,
  tracks: TrackProgress[],
  listenId: string | null,
): string | null {
  if (!sync || !listenId) return null;
  const track = sync.tracks.find((t) => t.source_ids.includes(listenId));
  return tracks.find((p) => track?.source_ids.includes(p.source_id))?.source_id ?? null;
}

/** Seconds of audio in all, and how many of them are transcribed. */
export function totals(tracks: TrackProgress[]): { done: number; total: number } {
  return tracks.reduce(
    (sum, t) => ({ done: sum.done + t.done_s, total: sum.total + t.total_s }),
    { done: 0, total: 0 },
  );
}

/**
 * Seconds of work left, judged from how much audio was done since
 * transcription started. Null until some has been.
 */
export function secondsLeft(
  start: { atMs: number; done: number },
  now: { atMs: number; done: number },
  total: number,
): number | null {
  const gained = now.done - start.done;
  const elapsed = (now.atMs - start.atMs) / 1000;
  if (gained <= 0 || elapsed <= 0) return null;
  return Math.max(0, (total - now.done) / (gained / elapsed));
}
