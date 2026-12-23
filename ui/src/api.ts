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
  /** The language spoken, when the reviewer has said which. */
  language?: string;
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
  /** The speech model to transcribe with. */
  model: string | null;
}

/** One word and when it was said, in seconds into its video's own file. */
export interface Word {
  text: string;
  start_s: number;
  end_s: number;
  /** How sure the model was, from 0 to 1. */
  p: number;
}

export interface Segment {
  start_s: number;
  end_s: number;
  text: string;
  confidence: number;
  words: Word[];
}

/** What the model heard on one video's audio, as far as it has come. */
export interface Transcript {
  source_id: string;
  model: string;
  language: string;
  done_samples: number;
  complete: boolean;
  segments: Segment[];
}

/** How far one audio track's transcript has come. */
export interface TrackProgress {
  /** The video whose audio is transcribed for the track. */
  source_id: string;
  done_s: number;
  total_s: number;
  complete: boolean;
}

export interface SpeechView {
  running: boolean;
  tracks: TrackProgress[];
}

export type SpeechEvent =
  | { kind: "loading" }
  | { kind: "progress"; source_id: string; tracks: TrackProgress[] }
  | { kind: "finished"; tracks: TrackProgress[] }
  | { kind: "stopped" }
  | { kind: "failed"; message: string };

export interface ModelView {
  id: string;
  size_bytes: number;
  present: boolean;
  recommended: boolean;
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
  setLanguage: (language: string | null) => invoke<CaseView>("set_language", { language }),
  startTranscription: (model: string) => invoke<void>("start_transcription", { model }),
  stopTranscription: () => invoke<void>("stop_transcription"),
  transcription: () => invoke<SpeechView>("transcription"),
  transcript: (id: string) => invoke<Transcript | null>("transcript", { id }),
  dropTranscript: (id: string) => invoke<SpeechView>("drop_transcript", { id }),
  models: () => invoke<ModelView[]>("models"),
  downloadModel: (id: string) => invoke<ModelView[]>("download_model", { id }),
  cancelDownload: () => invoke<void>("cancel_download"),
  setModel: (id: string | null) => invoke<Settings>("set_model", { id }),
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

export { errorText } from "./text";

export function onCopyProgress(handler: (p: { id: string; done: number }) => void): Promise<UnlistenFn> {
  return listen<{ id: string; done: number }>("copy", (e) => handler(e.payload));
}

export function onSpeech(handler: (event: SpeechEvent) => void): Promise<UnlistenFn> {
  return listen<SpeechEvent>("speech", (e) => handler(e.payload));
}

export function onDownload(handler: (p: { id: string; bytes: number }) => void): Promise<UnlistenFn> {
  return listen<{ id: string; bytes: number }>("download", (e) => handler(e.payload));
}
