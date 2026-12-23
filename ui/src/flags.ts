// Flags as the viewer shows them: each is kept as a position in one video's
// own file, and is put on the shared timeline by where that video now sits.

import type { Flag } from "./api";
import { type Camera, inRange, localAt, timelineAt } from "./timeline";

export interface PlacedFlag {
  flag: Flag;
  /** Its timeline time; null if its video is not in the case or not placed. */
  T: number | null;
}

/** The flags in the order of their moments, those with no moment last. */
export function placedFlags(flags: Flag[], cams: Camera[]): PlacedFlag[] {
  const placed = flags.map((flag) => {
    const cam = cams.find((c) => c.id === flag.source_id);
    return { flag, T: cam ? timelineAt(cam, flag.local_s) : null };
  });
  return placed.sort((a, b) => {
    if (a.T === null || b.T === null) return Number(a.T === null) - Number(b.T === null);
    return a.T - b.T;
  });
}

/**
 * The video to keep a flag at timeline time T against, and the position in
 * it: the one being listened to if it was recording then, else the first
 * that was. Null if none was.
 */
export function anchorFor(
  cams: Camera[],
  listenId: string | null,
  T: number,
): { sourceId: string; local: number } | null {
  const recording = cams.filter((c) => inRange(c, T));
  const cam = recording.find((c) => c.id === listenId) ?? recording[0];
  return cam ? { sourceId: cam.id, local: Math.max(0, localAt(cam, T)) } : null;
}

/** Text as a file name: nothing a file system would refuse. */
export function fileName(text: string): string {
  const cleaned = text.replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ").replace(/\s+/g, " ").trim();
  return cleaned.replace(/^\.+/, "").slice(0, 120).trim() || "export";
}
