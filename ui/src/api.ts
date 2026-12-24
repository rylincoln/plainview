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
  speakers?: Speaker[];
  flags?: Flag[];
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
  /** Whether the app may ask if a newer version is out; null until answered. */
  check_updates: boolean | null;
}

/** A released version newer than the one running. */
export interface Update {
  version: string;
  /** The page to get it from. */
  url: string;
  /** Whether it was published as a test version. */
  test: boolean;
}

/** Someone heard in the recordings, as the reviewer names them. */
export interface Speaker {
  id: string;
  name: string;
}

/** Words of a transcript that a flag was made from, as they were then. */
export interface Quote {
  source_id: string;
  first: number;
  end: number;
  text: string;
}

/** A moment the reviewer has marked, as a position in one video's own file. */
export interface Flag {
  id: string;
  source_id: string;
  local_s: number;
  note: string;
  quote?: Quote;
  created: string;
}

/** A flag's quote as it reads now. */
export interface QuoteNow {
  text: string;
  /** Whether any of it is a person's correction. */
  corrected: boolean;
}

export type ExportWhat = { kind: "transcript"; source_id: string } | { kind: "all_transcripts" } | { kind: "flags" };
export type ExportFormat = "text" | "pdf" | "csv";

/** A line of a transcript as the reviewer has it. */
export interface Line {
  /** The machine's words it is made of; `first` names the line. */
  first: number;
  end: number;
  /** Seconds into its video's own file. */
  start_s: number;
  end_s: number;
  text: string;
  /** The words of `text`: where the line can be split. */
  words: string[];
  /** What the machine heard. */
  machine_text: string;
  /** Whether `text` is the reviewer's. */
  edited: boolean;
  /** A speaker's id. */
  speaker: string | null;
  /** Whether the model was unsure of it and nobody has corrected it. */
  low: boolean;
}

/** Reviewer's work on a transcript that was set aside when it was made again. */
export interface Aside {
  /** Names it when it is weighed or put back. */
  name: string;
  /** When it was set aside. */
  when: string;
  /** How many of its lines have a correction or a speaker; the others were only split or joined. */
  lines: number;
}

/** A line of set-aside work that cannot be put back. */
export interface LeftLine {
  text: string | null;
  /** A speaker's id. */
  speaker: string | null;
  /** What the machine had heard there, where that was kept. */
  heard: string | null;
}

/** What putting set-aside work back would do, or did. */
export interface Weighed {
  /** How many corrected or labelled lines go back. */
  fits: number;
  /** How many lines that were only split or joined go back. */
  shaped: number;
  /** How many of those go back by their place alone, unchecked. */
  unchecked: number;
  left: LeftLine[];
  /** Whether work on the transcript now is set aside in its turn. */
  replaces: boolean;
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
  lines: (id: string) => invoke<Line[]>("lines", { id }),
  editLine: (id: string, first: number, text: string | null) => invoke<Line[]>("edit_line", { id, first, text }),
  labelLines: (id: string, firsts: number[], speaker: string | null) =>
    invoke<Line[]>("label_lines", { id, firsts, speaker }),
  splitLine: (id: string, first: number, before: number) => invoke<Line[]>("split_line", { id, first, before }),
  mergeLine: (id: string, first: number) => invoke<Line[]>("merge_line", { id, first }),
  setAside: (id: string) => invoke<Aside[]>("set_aside", { id }),
  weighSetAside: (id: string, name: string) => invoke<Weighed>("weigh_set_aside", { id, name }),
  putBack: (id: string, name: string) => invoke<{ done: Weighed; lines: Line[] }>("put_back", { id, name }),
  addSpeaker: (name: string) => invoke<CaseView>("add_speaker", { name }),
  renameSpeaker: (id: string, name: string) => invoke<CaseView>("rename_speaker", { id, name }),
  removeSpeaker: (id: string) => invoke<CaseView>("remove_speaker", { id }),
  addFlag: (sourceId: string, localS: number, note: string, line: { source_id: string; first: number } | null) =>
    invoke<CaseView>("add_flag", { sourceId, localS, note, line }),
  setFlagNote: (id: string, note: string) => invoke<CaseView>("set_flag_note", { id, note }),
  removeFlag: (id: string) => invoke<CaseView>("remove_flag", { id }),
  quotes: () => invoke<Record<string, QuoteNow>>("quotes"),
  /** Writes a transcript or the list of flags to the file `to`. */
  exportFile: (what: ExportWhat, format: ExportFormat, to: string) => invoke<void>("export", { what, format, to }),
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
  setCheckUpdates: (allowed: boolean) => invoke<Settings>("set_check_updates", { allowed }),
  /** Asks only if the user has allowed it; null when there is nothing newer. */
  checkUpdate: () => invoke<Update | null>("check_update"),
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
