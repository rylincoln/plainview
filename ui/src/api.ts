// What the app's own side offers the window. Types mirror its JSON.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type SyncQuality = "good" | "low" | "no_audio" | "manual";
export type DriftStatus = "steady" | "fitted" | "unstable" | "too_short";

export interface SourceFile {
  id: string;
  path: string;
  file_name: string;
  size_bytes: number;
  sha256: string;
  duration_s: number;
  width: number;
  height: number;
  has_audio: boolean;
}

export interface Placement {
  source_id: string;
  offset_s: number;
  rate: number;
  synced_via: string | null;
  confidence_z: number | null;
  quality: SyncQuality;
  drift_status: DriftStatus;
  track_id: string;
}

export interface Track {
  id: string;
  source_ids: string[];
  offset_s: number;
  rate: number;
  loudness: string;
}

export interface SyncResult {
  reference_id: string;
  placements: Placement[];
  tracks: Track[];
}

export interface WallClock {
  source_id: string;
  local_s: number;
  at: string;
}

export interface Case {
  name: string;
  created: string;
  sources: SourceFile[];
  sync: SyncResult | null;
  manual_offsets: Record<string, number>;
  wall_clock?: WallClock;
}

export interface FileView {
  present: boolean;
  play_path: string;
  uses_copy: boolean;
}

export interface CaseView {
  dir: string;
  case: Case;
  files: Record<string, FileView>;
  importing: boolean;
  needs_import: boolean;
}

export interface Recent {
  dir: string;
  name: string;
  opened_unix: number;
  present: boolean;
}

export interface Settings {
  ffmpeg_dir: string | null;
}

export type Stage = "fingerprint" | "decode" | "sync";

export type ImportEvent =
  | { kind: "progress"; stage: Stage; source_id: string | null; done: number; total: number }
  | { kind: "finished"; view: CaseView }
  | { kind: "cancelled"; view: CaseView | null }
  | { kind: "failed"; message: string; view: CaseView | null };

export const api = {
  recentCases: () => invoke<Recent[]>("recent_cases"),
  forgetRecent: (dir: string) => invoke<Recent[]>("forget_recent", { dir }),
  createCase: (parent: string, name: string) => invoke<CaseView>("create_case", { parent, name }),
  openCase: (dir: string) => invoke<CaseView>("open_case", { dir }),
  closeCase: () => invoke<void>("close_case"),
  currentCase: () => invoke<CaseView | null>("current_case"),
  addVideos: (paths: string[]) => invoke<void>("add_videos", { paths }),
  resumeImport: () => invoke<void>("resume_import"),
  cancelImport: () => invoke<void>("cancel_import"),
  removeVideo: (id: string) => invoke<CaseView>("remove_video", { id }),
  setManualOffset: (id: string, offsetS: number | null) =>
    invoke<CaseView>("set_manual_offset", { id, offsetS }),
  setWallClock: (reading: WallClock | null) => invoke<CaseView>("set_wall_clock", { reading }),
  relocateVideo: (id: string, path: string) => invoke<CaseView>("relocate_video", { id, path }),
  makePlaybackCopy: (id: string, maxHeight: number | null) =>
    invoke<CaseView>("make_playback_copy", { id, maxHeight }),
  dropPlaybackCopy: (id: string) => invoke<CaseView>("drop_playback_copy", { id }),
  /** Writes a line to the terminal the app was started from, if any. */
  note: (line: string) => void invoke("note", { line }).catch(() => {}),
  selfTestOnly: () => invoke<boolean>("self_test_only"),
  settings: () => invoke<Settings>("settings"),
  setFfmpegDir: (dir: string | null) => invoke<Settings>("set_ffmpeg_dir", { dir }),
};

export function onImport(handler: (event: ImportEvent) => void): Promise<UnlistenFn> {
  return listen<ImportEvent>("import", (e) => handler(e.payload));
}

/** The address at which the window can load a file of the open case. */
export function fileUrl(path: string): string {
  return convertFileSrc(path);
}

/** A command's failure as text to show. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
}

export function onCopyProgress(handler: (p: { id: string; done: number }) => void): Promise<UnlistenFn> {
  return listen<{ id: string; done: number }>("copy", (e) => handler(e.payload));
}
