// The cameras of a case as the viewer needs them.

import type { CaseView, SourceFile } from "./api";
import type { Camera } from "./timeline";

const VIDEO_EXTENSIONS = [
  "mp4", "m4v", "mov", "mkv", "avi", "wmv", "asf", "webm", "mpg", "mpeg",
  "mts", "m2ts", "ts", "3gp", "flv", "vob",
];

export const videoExtensions: readonly string[] = VIDEO_EXTENSIONS;

/** Whether a file looks like a video, going by its name. */
export function isVideoName(path: string): boolean {
  const dot = path.lastIndexOf(".");
  const slash = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  if (dot <= slash + 1) return false;
  return VIDEO_EXTENSIONS.includes(path.slice(dot + 1).toLowerCase());
}

/** The placed cameras of a case, in the order its videos were added. */
export function camerasOf(view: CaseView): Camera[] {
  const sync = view.case.sync;
  if (!sync) return [];
  const cams: Camera[] = [];
  for (const source of view.case.sources) {
    const placement = sync.placements.find((p) => p.source_id === source.id);
    if (!placement) continue;
    cams.push({
      id: source.id,
      label: source.file_name,
      offset: placement.offset_s,
      rate: placement.rate,
      duration: source.duration_s,
    });
  }
  return cams;
}

/** The camera to listen to at first: the first one with sound. */
export function firstToHear(sources: SourceFile[], cams: Camera[]): string | null {
  const placed = sources.filter((s) => cams.some((c) => c.id === s.id));
  return (placed.find((s) => s.has_audio) ?? placed[0])?.id ?? null;
}

export const TRACK_COLORS = ["#6cb6ff", "#f2a65a", "#8ddb8c", "#d2a8ff", "#ff9bce"];
