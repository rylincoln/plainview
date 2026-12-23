// A transcript as the viewer shows it: lines on the shared timeline, the line
// being said, and search.

import type { SyncResult, TrackProgress, Transcript } from "./api";
import { type Camera, timelineAt } from "./timeline";

/** A line the model was less sure of than this is marked. */
export const LOW_CONFIDENCE = 0.6;

export interface Line {
  /** Timeline times, in seconds. */
  start: number;
  end: number;
  text: string;
  /** Whether the model was unsure of it. */
  low: boolean;
}

/** The transcript's lines placed on the timeline by the camera it was made from. */
export function linesOf(transcript: Transcript, cam: Camera): Line[] {
  return transcript.segments.map((s) => ({
    start: timelineAt(cam, s.start_s),
    end: timelineAt(cam, s.end_s),
    text: s.text,
    low: s.confidence < LOW_CONFIDENCE,
  }));
}

/**
 * The line to show as current at timeline time T: the one being said, or
 * else the last one that was. -1 before the first line begins.
 */
export function lineAt(lines: Line[], T: number): number {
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
