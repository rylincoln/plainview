/**
 * What belongs to this computer and not to a case: its settings, whether a
 * newer version of the app is out, and its speech models. Components ask it
 * for every change, and it keeps the rules about asking over the network:
 * nothing is asked about new versions until the user has said it may be, and
 * then once each time the app runs.
 */

import type { ModelView, Settings, Update } from "./api";
import { errorText } from "./text";

/** The app side, as far as this store uses it; the tests fake it. */
export interface ComputerBackend {
  settings(): Promise<Settings>;
  setFfmpegDir(dir: string | null): Promise<Settings>;
  setCheckUpdates(allowed: boolean): Promise<Settings>;
  /** Null when there is nothing newer. */
  checkUpdate(): Promise<Update | null>;
  models(): Promise<ModelView[]>;
  downloadModel(id: string): Promise<ModelView[]>;
  cancelDownload(): Promise<void>;
  setModel(id: string | null): Promise<Settings>;
  /** Answers with a way to stop listening. */
  onDownload(handler: (p: { id: string; bytes: number }) => void): () => void;
}

export interface ComputerState {
  /** Null until read. */
  settings: Settings | null;
  /** A newer version that the user has not yet waved away. */
  update: Update | null;
  models: ModelView[];
  /** The model being downloaded and how much of it has come. */
  fetching: { id: string; bytes: number } | null;
}

/** Whether the user has still to say if the app may ask about new versions. */
export function asksAboutUpdates(state: ComputerState): boolean {
  return state.settings?.check_updates === null;
}

export class ComputerStore {
  /** Replaced, never altered, on every change. */
  state: ComputerState = { settings: null, update: null, models: [], fetching: null };
  private listeners = new Set<() => void>();
  /** Whether new versions have been asked about since the app started. */
  private looked = false;

  /** `report` is told of what goes wrong, for the user to read. */
  constructor(
    private backend: ComputerBackend,
    private report: (message: string) => void,
  ) {}

  /**
   * Reads the settings, asks about a new version if the user has allowed
   * that, and listens for news of a download.
   */
  start(): () => void {
    // Settings that cannot be read say nothing here; opening them does.
    this.backend.settings().then((settings) => this.took(settings), () => {});
    return this.backend.onDownload((p) => {
      const fetching = this.state.fetching;
      if (fetching && fetching.id === p.id) this.set({ fetching: p });
    });
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  };

  /** Reads the settings again, for the dialog that shows them. */
  async readSettings(): Promise<void> {
    await this.settle(() => this.backend.settings());
  }

  /** The folder that holds ffmpeg; null for the one that came with the app. */
  async setFfmpegDir(dir: string | null): Promise<void> {
    await this.settle(() => this.backend.setFfmpegDir(dir));
  }

  /** Keeps the user's answer to whether the app may ask about new versions. */
  async allowUpdateChecks(allowed: boolean): Promise<void> {
    await this.settle(() => this.backend.setCheckUpdates(allowed));
  }

  /** Puts the notice of a new version away until the app is next started. */
  dismissUpdate(): void {
    this.set({ update: null });
  }

  /** Reads which speech models there are and which are on this computer. */
  async readModels(): Promise<void> {
    try {
      this.set({ models: await this.backend.models() });
    } catch (e) {
      this.fail(e);
    }
  }

  /** Downloads a speech model. One at a time: a second asking is ignored. */
  async download(id: string): Promise<void> {
    if (this.state.fetching) return;
    this.set({ fetching: { id, bytes: 0 } });
    try {
      this.set({ models: await this.backend.downloadModel(id) });
    } catch (e) {
      this.fail(e);
    }
    this.set({ fetching: null });
  }

  cancelDownload(): void {
    this.backend.cancelDownload().catch(this.fail);
  }

  /** Makes `id` the model to transcribe with. Answers whether that was kept. */
  async chooseModel(id: string): Promise<boolean> {
    return this.settle(() => this.backend.setModel(id));
  }

  /** Makes one change to the settings and shows what it leaves. */
  private async settle(change: () => Promise<Settings>): Promise<boolean> {
    try {
      this.took(await change());
      return true;
    } catch (e) {
      this.fail(e);
      return false;
    }
  }

  /** Shows `settings`, and asks about a new version if they now allow it. */
  private took(settings: Settings): void {
    this.set({ settings });
    if (settings.check_updates !== true || this.looked) return;
    this.looked = true;
    // A check that fails says nothing: being offline is not worth a message.
    this.backend.checkUpdate().then(
      (update) => {
        // Not shown if the user has meanwhile said not to ask.
        if (update && this.state.settings?.check_updates === true) this.set({ update });
      },
      () => {},
    );
  }

  private fail = (e: unknown): void => this.report(errorText(e));

  private set(change: Partial<ComputerState>): void {
    this.state = { ...this.state, ...change };
    this.listeners.forEach((listener) => listener());
  }
}
