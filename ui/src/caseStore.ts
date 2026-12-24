// The case that is open in the window: what it holds, the import that is
// running, and what this computer can show of each video. Every change to the
// case goes through here, so the rules that follow a change (line the case up
// again, check new videos for a picture) are kept in one place.

import type {
  Aside,
  CaseView,
  ImportEvent,
  Line,
  ModelView,
  QuoteNow,
  Settings,
  SpeechEvent,
  SpeechView,
  TrackProgress,
  WallClock,
  Weighed,
} from "./api";
import { isVideoName } from "./cameras";
import { errorText, text } from "./text";
import { secondsLeft, totals } from "./transcript";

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
  setLanguage(language: string | null): Promise<CaseView>;
  transcription(): Promise<SpeechView>;
  lines(id: string): Promise<Line[]>;
  editLine(id: string, first: number, text: string | null): Promise<Line[]>;
  labelLines(id: string, firsts: number[], speaker: string | null): Promise<Line[]>;
  splitLine(id: string, first: number, before: number): Promise<Line[]>;
  mergeLine(id: string, first: number): Promise<Line[]>;
  setAside(id: string): Promise<Aside[]>;
  weighSetAside(id: string, name: string): Promise<Weighed>;
  putBack(id: string, name: string): Promise<{ done: Weighed; lines: Line[] }>;
  addSpeaker(name: string): Promise<CaseView>;
  renameSpeaker(id: string, name: string): Promise<CaseView>;
  removeSpeaker(id: string): Promise<CaseView>;
  addFlag(
    sourceId: string,
    localS: number,
    note: string,
    line: { source_id: string; first: number } | null,
  ): Promise<CaseView>;
  setFlagNote(id: string, note: string): Promise<CaseView>;
  removeFlag(id: string): Promise<CaseView>;
  quotes(): Promise<Record<string, QuoteNow>>;
  startTranscription(model: string): Promise<void>;
  stopTranscription(): Promise<void>;
  dropTranscript(id: string): Promise<SpeechView>;
  settings(): Promise<Settings>;
  models(): Promise<ModelView[]>;
  onSpeech(handler: (event: SpeechEvent) => void): () => void;
  /** The time now, in milliseconds. */
  now(): number;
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

/** How far the case's transcripts have come. */
export interface Speech {
  running: boolean;
  /** Whether the model is still being loaded. */
  loading: boolean;
  tracks: TrackProgress[];
  /** Seconds of work left, once that can be judged. */
  leftS: number | null;
}

export interface CaseState {
  view: CaseView | null;
  progress: Progress | null;
  /** Whether the import has been asked to stop and has not yet. */
  stopping: boolean;
  error: string | null;
  work: PictureWork | null;
  /** Null until it has been asked for. */
  speech: Speech | null;
  /**
   * Transcript lines, as the reviewer has them, by the id of the video whose
   * audio they are of.
   */
  lines: Record<string, Line[]>;
  /** What the quote of each flag that has one says now, by flag id. */
  quotes: Record<string, QuoteNow>;
}

const EMPTY: CaseState = {
  view: null,
  progress: null,
  stopping: false,
  error: null,
  work: null,
  speech: null,
  lines: {},
  quotes: {},
};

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
  /** Set when the user stops transcription or it fails: it is not started again unasked. */
  private speechHeld = false;
  /** When transcription started and how much audio was done by then. */
  private speechStart: { atMs: number; done: number } | null = null;
  /** Counts the times lines were asked for, and which asking each video shows. */
  private asked = 0;
  private shown: Record<string, number> = {};

  constructor(private backend: Backend) {}

  /** Takes up the case the app has open and listens for news of it. */
  start(): () => void {
    this.backend.currentCase().then((view) => view && !this.state.view && this.adopt(view), this.fail);
    const stops = [
      this.backend.onImport((event) => this.imported(event)),
      this.backend.onSpeech((event) => void this.spoken(event)),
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
    this.speechHeld = false;
    this.set({ view, progress: null, stopping: false, work: null, speech: null, lines: {}, quotes: {} });
    void this.checkPictures();
    void this.refreshSpeech();
    void this.refreshQuotes();
  }

  close(): void {
    this.backend.closeCase().catch(this.fail);
    this.showing++;
    this.set({ view: null, progress: null, stopping: false, work: null, speech: null, lines: {}, quotes: {} });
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

  /** Says which language is spoken, or with null leaves it to be worked out. */
  setLanguage(language: string | null): Promise<boolean> {
    return this.edit(() => this.backend.setLanguage(language));
  }

  /** Transcribes the case with the model `model`, carrying on from what is done. */
  async transcribe(model: string): Promise<void> {
    const current = this.sameCase();
    this.speechHeld = false;
    try {
      await this.backend.startTranscription(model);
      if (!current()) return;
      const tracks = this.state.speech?.tracks ?? [];
      this.speechStart = { atMs: this.backend.now(), done: totals(tracks).done };
      this.set({ speech: { running: true, loading: true, tracks, leftS: null } });
    } catch (e) {
      if (current()) this.fail(e);
    }
  }

  /** Stops transcription. What is done stays, and it is not started again unasked. */
  stopSpeech(): void {
    this.speechHeld = true;
    this.backend.stopTranscription().catch(this.fail);
  }

  /** Throws a video's transcript away, to have it made again. */
  async redoTranscript(id: string): Promise<void> {
    const current = this.sameCase();
    try {
      const speech = await this.backend.dropTranscript(id);
      if (!current()) return;
      const { [id]: _gone, ...lines } = this.state.lines;
      // An answer still on its way is about the transcript thrown away.
      this.shown[id] = ++this.asked;
      this.set({ speech: { ...speech, loading: false, leftS: null }, lines });
      void this.refreshQuotes();
    } catch (e) {
      if (current()) this.fail(e);
    }
  }

  /** Corrects a line's text; null puts back what the machine heard. */
  editLine(id: string, first: number, text: string | null): Promise<boolean> {
    return this.review(id, () => this.backend.editLine(id, first, text));
  }

  /** Says who spoke the lines that begin with `firsts`; null for nobody. */
  labelLines(id: string, firsts: number[], speaker: string | null): Promise<boolean> {
    return this.review(id, () => this.backend.labelLines(id, firsts, speaker));
  }

  /** Splits a line in two, the second starting with its word `before`. */
  splitLine(id: string, first: number, before: number): Promise<boolean> {
    return this.review(id, () => this.backend.splitLine(id, first, before));
  }

  /** Joins a line to the one after it. */
  mergeLine(id: string, first: number): Promise<boolean> {
    return this.review(id, () => this.backend.mergeLine(id, first));
  }

  /**
   * The work on the transcript of the video `id` that was set aside when the
   * transcript was made again, newest first. None if it cannot be read.
   */
  setAside(id: string): Promise<Aside[]> {
    return this.backend.setAside(id).catch(() => []);
  }

  /** What putting the set-aside work called `name` back would do; null if that cannot be told. */
  async weighSetAside(id: string, name: string): Promise<Weighed | null> {
    const current = this.sameCase();
    try {
      return await this.backend.weighSetAside(id, name);
    } catch (e) {
      if (current()) this.fail(e);
      return null;
    }
  }

  /**
   * Puts the set-aside work called `name` back on the transcript of the video
   * `id`, and answers what went back; null if nothing was done.
   */
  async putBack(id: string, name: string): Promise<Weighed | null> {
    let done: Weighed | null = null;
    const made = await this.review(id, async () => {
      const back = await this.backend.putBack(id, name);
      done = back.done;
      return back.lines;
    });
    return made ? done : null;
  }

  addSpeaker(name: string): Promise<boolean> {
    return this.edit(() => this.backend.addSpeaker(name));
  }

  renameSpeaker(id: string, name: string): Promise<boolean> {
    return this.edit(() => this.backend.renameSpeaker(id, name));
  }

  /** Takes a speaker off the list; their lines lose the label. */
  removeSpeaker(id: string): Promise<boolean> {
    return this.edit(() => this.backend.removeSpeaker(id));
  }

  /**
   * Flags the moment `localS` seconds into the video `sourceId`. `line` is
   * the transcript line it is flagged from, if any. Answers the new flag's
   * id, or null if it could not be made.
   */
  async flag(
    sourceId: string,
    localS: number,
    note: string,
    line: { source_id: string; first: number } | null,
  ): Promise<string | null> {
    const made = await this.edit(() => this.backend.addFlag(sourceId, localS, note, line));
    return (made && this.state.view?.case.flags?.at(-1)?.id) || null;
  }

  noteFlag(id: string, note: string): Promise<boolean> {
    return this.edit(() => this.backend.setFlagNote(id, note));
  }

  unflag(id: string): Promise<boolean> {
    return this.edit(() => this.backend.removeFlag(id));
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
      void this.refreshSpeech();
      void this.refreshQuotes();
      return true;
    } catch (e) {
      if (current()) this.fail(e);
      return false;
    }
  }

  /**
   * Makes one change to the transcript of the video `id` and shows the lines
   * it leaves. Answers whether it was made; a failure is reported here and
   * the lines stay as they were.
   */
  private async review(id: string, change: () => Promise<Line[]>): Promise<boolean> {
    const current = this.sameCase();
    try {
      await this.showLines(id, change, current);
      void this.refreshQuotes();
      return current();
    } catch (e) {
      if (current()) this.fail(e);
      return false;
    }
  }

  /**
   * Shows what `ask` answers as the lines of `id`, unless something asked
   * later has been shown already: answers can come back out of order.
   */
  private async showLines(id: string, ask: () => Promise<Line[]>, current: () => boolean): Promise<void> {
    const asked = ++this.asked;
    const lines = await ask();
    if (!current() || asked < (this.shown[id] ?? 0)) return;
    this.shown[id] = asked;
    this.set({ lines: { ...this.state.lines, [id]: lines } });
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
    void this.refreshSpeech();
  }

  /**
   * Finds out how far the case's transcripts have come, reads the ones not
   * yet read, and carries transcription on if a model has been chosen.
   */
  private async refreshSpeech(): Promise<void> {
    if (!isReady(this.state.view)) return;
    const current = this.sameCase();
    try {
      const speech = await this.backend.transcription();
      if (!current()) return;
      const was = this.state.speech;
      this.set({ speech: { loading: false, leftS: null, ...was, ...speech } });
      for (const track of speech.tracks) {
        if (track.done_s > 0) await this.readLines(track.source_id, current);
      }
      if (speech.running || this.speechHeld || speech.tracks.every((t) => t.complete)) return;
      const [settings, models] = await Promise.all([this.backend.settings(), this.backend.models()]);
      if (!current() || this.state.speech?.running) return;
      const chosen = models.find((m) => m.id === settings.model && m.present);
      if (chosen) await this.transcribe(chosen.id);
    } catch (e) {
      if (current()) this.fail(e);
    }
  }

  /** Reads what the flags' quotes say now: a correction changes them. */
  private async refreshQuotes(): Promise<void> {
    const current = this.sameCase();
    const quoting = this.state.view?.case.flags?.some((f) => f.quote);
    if (!quoting) {
      if (Object.keys(this.state.quotes).length) this.set({ quotes: {} });
      return;
    }
    try {
      const quotes = await this.backend.quotes();
      if (current()) this.set({ quotes });
    } catch (e) {
      if (current()) this.fail(e);
    }
  }

  private readLines(id: string, current: () => boolean): Promise<void> {
    return this.showLines(id, () => this.backend.lines(id), current);
  }

  private async spoken(event: SpeechEvent): Promise<void> {
    const speech = this.state.speech;
    if (!speech) return;
    const current = this.sameCase();
    switch (event.kind) {
      case "loading":
        return this.set({ speech: { ...speech, running: true, loading: true } });
      case "progress": {
        const done = totals(event.tracks);
        const now = { atMs: this.backend.now(), done: done.done };
        const leftS = this.speechStart ? secondsLeft(this.speechStart, now, done.total) : null;
        this.set({ speech: { running: true, loading: false, tracks: event.tracks, leftS } });
        return this.readLines(event.source_id, current).catch(this.fail);
      }
      case "finished":
        return this.set({ speech: { running: false, loading: false, tracks: event.tracks, leftS: null } });
      case "stopped":
        return this.set({ speech: { ...speech, running: false, loading: false, leftS: null } });
      case "failed":
        this.speechHeld = true;
        this.set({ speech: { ...speech, running: false, loading: false, leftS: null } });
        return this.report(`${text.speech.failed}: ${event.message}`);
    }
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
