import { describe, expect, it } from "vitest";
import type { ModelView, Settings, Update } from "./api";
import { asksAboutUpdates, type ComputerBackend, ComputerStore } from "./computerStore";

const settle = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

const NEWER: Update = { version: "0.2.0", url: "https://example.invalid/releases", test: true };
const model = (id: string, present: boolean): ModelView => ({ id, size_bytes: 100, present, recommended: false });

class Fake implements ComputerBackend {
  calls: string[] = [];
  kept: Settings = { ffmpeg_dir: null, model: null, check_updates: null };
  /** What asking about a new version answers. */
  newer: Promise<Update | null> = Promise.resolve(NEWER);
  /** Set to make the next change to the settings fail. */
  refuse: string | null = null;
  list: ModelView[] = [model("fast", true), model("best", false)];
  downloading: Promise<ModelView[]> | null = null;
  progress: ((p: { id: string; bytes: number }) => void) | null = null;

  private change(call: string, change: Partial<Settings>): Promise<Settings> {
    this.calls.push(call);
    if (this.refuse) return Promise.reject(this.refuse);
    this.kept = { ...this.kept, ...change };
    return Promise.resolve(this.kept);
  }
  settings = () => (this.refuse ? Promise.reject(this.refuse) : Promise.resolve(this.kept));
  setFfmpegDir = (dir: string | null) => this.change(`ffmpeg ${dir}`, { ffmpeg_dir: dir });
  setCheckUpdates = (allowed: boolean) => this.change(`updates ${allowed}`, { check_updates: allowed });
  setModel = (id: string | null) => this.change(`model ${id}`, { model: id });
  checkUpdate = () => {
    this.calls.push("check");
    return this.newer;
  };
  models = async () => this.list;
  downloadModel = (id: string) => {
    this.calls.push(`download ${id}`);
    return this.downloading ?? Promise.resolve(this.list.map((m) => ({ ...m, present: true })));
  };
  cancelDownload = async () => void this.calls.push("cancel");
  onDownload = (handler: (p: { id: string; bytes: number }) => void) => {
    this.progress = handler;
    return () => void (this.progress = null);
  };
}

function ready(prepare?: (fake: Fake) => void) {
  const fake = new Fake();
  prepare?.(fake);
  const errors: string[] = [];
  const store = new ComputerStore(fake, (message) => errors.push(message));
  const stop = store.start();
  return { fake, store, errors, stop };
}

describe("asking about new versions", () => {
  it("asks nothing until the user has said yes", async () => {
    const { fake, store } = ready();
    expect(asksAboutUpdates(store.state)).toBe(false);
    await settle();
    // The question is open, and nothing has gone out.
    expect(asksAboutUpdates(store.state)).toBe(true);
    expect(fake.calls).toEqual([]);

    await store.allowUpdateChecks(false);
    await settle();
    expect(asksAboutUpdates(store.state)).toBe(false);
    expect(fake.calls).toEqual(["updates false"]);
    expect(store.state.update).toBeNull();

    await store.allowUpdateChecks(true);
    await settle();
    expect(fake.calls).toEqual(["updates false", "updates true", "check"]);
    expect(store.state.update).toEqual(NEWER);
  });

  it("asks once each time the app runs, whatever is changed afterwards", async () => {
    const { fake, store } = ready((fake) => (fake.kept.check_updates = true));
    await settle();
    expect(fake.calls).toEqual(["check"]);
    expect(store.state.update).toEqual(NEWER);

    // Waved away, it stays away, and other changes do not ask again.
    store.dismissUpdate();
    await store.setFfmpegDir("/tools");
    await store.readSettings();
    await store.allowUpdateChecks(false);
    await store.allowUpdateChecks(true);
    await settle();
    expect(fake.calls.filter((c) => c === "check")).toHaveLength(1);
    expect(store.state.update).toBeNull();
    expect(store.state.settings?.ffmpeg_dir).toBe("/tools");
  });

  it("says nothing when the check fails or finds nothing", async () => {
    for (const newer of [Promise.reject("offline"), Promise.resolve(null)]) {
      const { store, errors } = ready((fake) => {
        fake.kept.check_updates = true;
        fake.newer = newer;
      });
      await settle();
      expect(store.state.update).toBeNull();
      expect(errors).toEqual([]);
    }
  });

  it("does not show an answer that comes after the user has said no", async () => {
    let answer!: (update: Update) => void;
    const { store } = ready((fake) => {
      fake.kept.check_updates = true;
      fake.newer = new Promise((resolve) => (answer = resolve));
    });
    await settle();
    await store.allowUpdateChecks(false);
    answer(NEWER);
    await settle();
    expect(store.state.update).toBeNull();
  });
});

describe("settings", () => {
  it("reports a change that is refused and keeps what was shown", async () => {
    const { fake, store, errors } = ready();
    await settle();
    fake.refuse = "the folder has no ffmpeg";
    await store.setFfmpegDir("/nowhere");
    expect(errors).toEqual(["the folder has no ffmpeg"]);
    expect(store.state.settings?.ffmpeg_dir).toBeNull();
    expect(await store.chooseModel("fast")).toBe(false);

    fake.refuse = null;
    expect(await store.chooseModel("fast")).toBe(true);
    expect(store.state.settings?.model).toBe("fast");
  });

  it("is silent when the settings cannot be read at the start", async () => {
    const { store, errors } = ready((fake) => (fake.refuse = "unreadable"));
    await settle();
    expect(store.state.settings).toBeNull();
    expect(asksAboutUpdates(store.state)).toBe(false);
    expect(errors).toEqual([]);
    // The settings dialog asking for them does say so.
    await store.readSettings();
    expect(errors).toEqual(["unreadable"]);
  });
});

describe("speech models", () => {
  it("downloads one at a time and follows only that one's progress", async () => {
    let finish!: (models: ModelView[]) => void;
    const { fake, store } = ready((fake) => {
      fake.downloading = new Promise((resolve) => (finish = resolve));
    });
    await store.readModels();
    expect(store.state.models.map((m) => m.present)).toEqual([true, false]);

    const first = store.download("best");
    expect(store.state.fetching).toEqual({ id: "best", bytes: 0 });
    await store.download("fast");
    fake.progress?.({ id: "fast", bytes: 99 });
    expect(store.state.fetching).toEqual({ id: "best", bytes: 0 });
    fake.progress?.({ id: "best", bytes: 40 });
    expect(store.state.fetching).toEqual({ id: "best", bytes: 40 });

    finish([model("fast", true), model("best", true)]);
    await first;
    expect(fake.calls).toEqual(["download best"]);
    expect(store.state.fetching).toBeNull();
    expect(store.state.models.every((m) => m.present)).toBe(true);
    // Progress that arrives late is about nothing.
    fake.progress?.({ id: "best", bytes: 100 });
    expect(store.state.fetching).toBeNull();
  });

  it("reports a download that fails and is ready for another", async () => {
    const { fake, store, errors } = ready((fake) => (fake.downloading = Promise.reject("no connection")));
    await store.download("best");
    expect(errors).toEqual(["no connection"]);
    expect(store.state.fetching).toBeNull();
    store.cancelDownload();
    await settle();
    expect(fake.calls).toEqual(["download best", "cancel"]);
  });

  it("stops listening when asked", () => {
    const { fake, stop } = ready();
    expect(fake.progress).not.toBeNull();
    stop();
    expect(fake.progress).toBeNull();
  });
});
