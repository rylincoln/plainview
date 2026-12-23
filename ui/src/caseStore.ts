// The case that is open in the window: what it holds, the import that is
// running, and what this computer can show of each video. Every change to the
// case goes through here, so the rules that follow a change (line the case up
// again, check new videos for a picture) are kept in one place.

import type { CaseView, ImportEvent, WallClock } from "./api";
import { isVideoName } from "./cameras";
import { errorText, text } from "./text";

export type Progress = Extract<ImportEvent, { kind: "progress" }>;

/** What a look at a video found. `ok` is null when it could not be told. */
export interface Probe {
  ok: boolean | null;
  /** What was seen, for a report. */
  detail: string;
}

/** Everything the store needs from outside the page's own logic. */
export interface Backend {
  currentCase(): Promise<CaseView | null>;
  closeCase(): Promise<void>;
  addVideos(paths: string[]): Promise<void>;
  resumeImport(): Promise<void>;
  cancelImport(): Promise<void>;
  removeVideo(id: string): Promise<CaseView>;
  setManualOffset(id: string, offsetS: number | null): Promise<CaseView>;
  setWallClock(reading: WallClock | null): Promise<CaseView>;
  relocateVideo(id: string, path: string): Promise<CaseView>;
  makePlaybackCopy(id: string, maxHeight: number | null): Promise<CaseView>;
  dropPlaybackCopy(id: string): Promise<CaseView>;
  /** Both answer with a way to stop listening. */
  onImport(handler: (event: ImportEvent) => void): () => void;
  onCopyProgress(handler: (p: { id: string; done: number }) => void): () => void;
  /** Tries the file at `path` and says whether this computer shows its picture. */
  probe(path: string): Promise<Probe>;
  /** What an earlier probe on this computer found for a file, by fingerprint. */
  verdict(sha256: string): boolean | null;
  remember(sha256: string, ok: boolean): void;
  /** Settles when the window is next looked at. */
  whenInView(): Promise<void>;
  /** A line for whoever started the app from a terminal. */
  note(line: string): void;
}

/** The one video being checked, or copied when `copying` is its share done. */
export interface PictureWork {
  id: string;
  copying: number | null;
}

/** What this computer can show of one video. */
export type Picture = "unchecked" | "checking" | "fine" | "none" | { copying: number };

export interface CaseState {
  view: CaseView | null;
  progress: Progress | null;
  /** Whether the import has been asked to stop and has not yet. */
  stopping: boolean;
  error: string | null;
  work: PictureWork | null;
}

const EMPTY: CaseState = { view: null, progress: null, stopping: false, error: null, work: null };

/** Whether the case is lined up and nothing is being imported. */
export function isReady(view: CaseView | null): view is CaseView {
  return !!view && !!view.case.sync && !view.importing && !view.needs_import;
}

export class CaseStore {
  /** Replaced, never altered, on every change. */
  state: CaseState = EMPTY;
  private listeners = new Set<() => void>();
  /** Counts the cases shown, so that late answers about an earlier one are dropped. */
  private showing = 0;

  constructor(private backend: Backend) {}

  /** Takes up the case the app has open and listens for news of it. */
  start(): () => void {
    this.backend.currentCase().then((view) => view && !this.state.view && this.adopt(view), this.fail);
    const stops = [
      this.backend.onImport((event) => this.imported(event)),
      this.backend.onCopyProgress((p) => {
        const work = this.state.work;
        if (work && work.id === p.id && work.copying !== null) this.set({ work: { ...work, copying: p.done } });
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  /** Shows a case that has just been opened or created. */
  adopt(view: CaseView): void {
    this.showing++;
    this.set({ view, progress: null, stopping: false, work: null });
    void this.checkPictures();
  }

  close(): void {
    this.backend.closeCase().catch(this.fail);
    this.showing++;
    this.set({ view: null, progress: null, stopping: false, work: null });
  }

  /** Adds the videos among `paths` and brings the case up to date. */
  addVideos(paths: string[]): Promise<void> {
    const videos = paths.filter(isVideoName);
    if (videos.length < paths.length) this.report(text.importing.dropped(paths.length - videos.length));
    return videos.length ? this.startImport(videos) : Promise.resolve();
  }

  /** Carries on an import that stopped part of the way. */
  resume(): Promise<void> {
    return this.startImport([]);
  }

  /** Stops the import or the playback copy that is running. */
  stop(): void {
    if (this.state.view?.importing) this.set({ stopping: true });
    this.backend.cancelImport().catch(this.fail);
  }

  remove(id: string): Promise<boolean> {
    return this.edit(() => this.backend.removeVideo(id));
  }

  /** Places a video by hand, in seconds after the first video's start; null undoes it. */
  place(id: string, offsetS: number | null): Promise<boolean> {
    return this.edit(() => this.backend.setManualOffset(id, offsetS));
  }

  setClock(reading: WallClock | null): Promise<boolean> {
    return this.edit(() => this.backend.setWallClock(reading));
  }

  /** Points a video at the file `path`, for one that was moved or renamed. */
  relocate(id: string, path: string): Promise<boolean> {
    return this.edit(() => this.backend.relocateVideo(id, path));
  }

  /** Shows a video itself again, in place of its playback copy. */
  dropCopy(id: string): Promise<boolean> {
    return this.edit(() => this.backend.dropPlaybackCopy(id));
  }

  /** Makes playback copies one after another, no taller than `maxHeight` lines. */
  async makeCopies(ids: string[], maxHeight: number | null): Promise<void> {
    if (this.state.work) return;
    const current = this.sameCase();
    for (const id of ids) {
      if (!(await this.copy(id, maxHeight, "")) || !current()) break;
    }
    if (!current()) return;
    this.set({ work: null });
    void this.checkPictures();
  }

  /** What this computer can show of the video `id`. */
  picture(id: string): Picture {
    const { view, work } = this.state;
    if (work?.id === id) return work.copying === null ? "checking" : { copying: work.copying };
    if (view?.files[id]?.uses_copy) return "fine";
    const sha = view?.case.sources.find((s) => s.id === id)?.sha256;
    const known = sha ? this.backend.verdict(sha) : null;
    return known === null ? "unchecked" : known ? "fine" : "none";
  }

  report(message: string): void {
    this.set({ error: message });
  }

  dismissError(): void {
    this.set({ error: null });
  }

  private fail = (e: unknown): void => this.report(errorText(e));

  private set(change: Partial<CaseState>): void {
    this.state = { ...this.state, ...change };
    for (const listener of this.listeners) listener();
  }

  /** Answers, later on, whether the case shown now is still the one shown. */
  private sameCase(): () => boolean {
    const showing = this.showing;
    return () => this.showing === showing;
  }

  /**
   * Makes one change to the case, then lines it up again if it now needs
   * that. Answers whether the change was made; a failure is reported here.
   */
  private async edit(change: () => Promise<CaseView>): Promise<boolean> {
    const current = this.sameCase();
    try {
      const view = await change();
      if (!current()) return false;
      this.set({ view });
      if (view.needs_import) await this.startImport([]);
      else void this.checkPictures();
      return true;
    } catch (e) {
      if (current()) this.fail(e);
      return false;
    }
  }

  private async startImport(add: string[]): Promise<void> {
    const view = this.state.view;
    if (!view || view.importing) return;
    const current = this.sameCase();
    try {
      this.set({ progress: null, stopping: false });
      await (add.length ? this.backend.addVideos(add) : this.backend.resumeImport());
      if (current() && this.state.view) this.set({ view: { ...this.state.view, importing: true } });
    } catch (e) {
      if (current()) this.fail(e);
    }
  }

  private imported(event: ImportEvent): void {
    if (event.kind === "progress") return this.set({ progress: event });
    this.set({ progress: null, stopping: false });
    if (event.view && event.view.dir === this.state.view?.dir) this.set({ view: event.view });
    if (event.kind === "failed") this.report(`${text.importing.failed}: ${event.message}`);
    void this.checkPictures();
  }

  /**
   * Tries, one at a time, each video of a ready case that has not been tried
   * on this computer, and makes a playback copy of one with no picture.
   */
  private async checkPictures(): Promise<void> {
    const view = this.state.view;
    if (!isReady(view) || this.state.work) return;
    const source = view.case.sources.find((s) => {
      const file = view.files[s.id];
      return file?.present && !file.uses_copy && s.sha256 && this.backend.verdict(s.sha256) === null;
    });
    if (!source) return;
    const current = this.sameCase();

    this.set({ work: { id: source.id, copying: null } });
    let result: Probe;
    try {
      result = await this.backend.probe(view.files[source.id].play_path);
    } catch (e) {
      result = { ok: false, detail: errorText(e) };
    }
    if (!current()) return;
    const found = result.ok === null ? "not told" : result.ok ? "ok" : "NO PICTURE";
    this.backend.note(`picture check: ${source.id}: ${found} (${result.detail})`);
    if (result.ok === null) {
      await this.backend.whenInView();
      if (!current()) return;
    } else {
      this.backend.remember(source.sha256, result.ok);
      if (!result.ok) await this.copy(source.id, null, ` (${result.detail})`);
      if (!current()) return;
    }
    this.set({ work: null });
    void this.checkPictures();
  }

  /** Makes one playback copy; false if it could not be made. */
  private async copy(id: string, maxHeight: number | null, why: string): Promise<boolean> {
    const current = this.sameCase();
    const name = this.state.view?.case.sources.find((s) => s.id === id)?.file_name ?? id;
    this.set({ work: { id, copying: 0 } });
    try {
      const view = await this.backend.makePlaybackCopy(id, maxHeight);
      if (current()) this.set({ view });
      return true;
    } catch (e) {
      if (current()) this.report(text.picture.failed(name, `${errorText(e)}${why}`));
      return false;
    }
  }
}
