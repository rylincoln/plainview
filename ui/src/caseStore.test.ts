import { describe, expect, it } from "vitest";
import type { CaseView, ImportEvent, SourceFile } from "./api";
import { type Backend, CaseStore, type Probe } from "./caseStore";

function source(id: string): SourceFile {
  return {
    id,
    path: `/videos/${id}.mp4`,
    file_name: `${id}.mp4`,
    size_bytes: 1,
    sha256: `sha-${id}`,
    duration_s: 60,
    width: 1280,
    height: 720,
    has_audio: true,
  };
}

/** A case of the given videos, lined up unless `change` says otherwise. */
function caseOf(ids: string[], change: Partial<CaseView> = {}): CaseView {
  return {
    dir: "/cases/one",
    case: {
      name: "One",
      created: "",
      sources: ids.map(source),
      sync: { reference_id: ids[0] ?? "", placements: [], tracks: [] },
      manual_offsets: {},
    },
    files: Object.fromEntries(
      ids.map((id) => [id, { present: true, play_path: `/videos/${id}.mp4`, uses_copy: false }]),
    ),
    importing: false,
    needs_import: false,
    ...change,
  };
}

/** A promise settled from outside, for answers that come when the test says. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** Lets everything that is ready to run, run. */
const settle = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

class Fake implements Backend {
  calls: string[] = [];
  verdicts = new Map<string, boolean>();
  notes: string[] = [];
  /** What the next look at each path finds; a path not listed shows a picture. */
  probes = new Map<string, Promise<Probe>>();
  /** What each command answers with. */
  next: CaseView = caseOf([]);
  copies = new Map<string, Promise<CaseView>>();
  inView = deferred<void>();
  private importHandler: (event: ImportEvent) => void = () => {};
  private copyHandler: (p: { id: string; done: number }) => void = () => {};

  private answer(call: string): Promise<CaseView> {
    this.calls.push(call);
    return Promise.resolve(this.next);
  }
  currentCase = async () => null;
  closeCase = async () => void this.calls.push("close");
  addVideos = async (paths: string[]) => void this.calls.push(`add ${paths.join(",")}`);
  resumeImport = async () => void this.calls.push("resume");
  cancelImport = async () => void this.calls.push("cancel");
  removeVideo = (id: string) => this.answer(`remove ${id}`);
  setManualOffset = (id: string, s: number | null) => this.answer(`place ${id} ${s}`);
  setWallClock = () => this.answer("clock");
  relocateVideo = (id: string, path: string) => this.answer(`relocate ${id} ${path}`);
  dropPlaybackCopy = (id: string) => this.answer(`drop ${id}`);
  makePlaybackCopy = (id: string, maxHeight: number | null) => {
    this.calls.push(`copy ${id} ${maxHeight}`);
    return this.copies.get(id) ?? Promise.resolve(this.next);
  };
  onImport = (handler: (event: ImportEvent) => void) => {
    this.importHandler = handler;
    return () => {};
  };
  onCopyProgress = (handler: (p: { id: string; done: number }) => void) => {
    this.copyHandler = handler;
    return () => {};
  };
  probe = (path: string) => {
    this.calls.push(`probe ${path}`);
    return this.probes.get(path) ?? Promise.resolve({ ok: true, detail: "1280x720" });
  };
  verdict = (sha: string) => this.verdicts.get(sha) ?? null;
  remember = (sha: string, ok: boolean) => void this.verdicts.set(sha, ok);
  whenInView = () => this.inView.promise;
  note = (line: string) => void this.notes.push(line);

  emit(event: ImportEvent) {
    this.importHandler(event);
  }
  copied(id: string, done: number) {
    this.copyHandler({ id, done });
  }
}

function setup(view: CaseView | null = null) {
  const fake = new Fake();
  const store = new CaseStore(fake);
  store.start();
  if (view) store.adopt(view);
  return { fake, store };
}

/** A case whose videos are already known to show a picture here. */
function checked(fake: Fake, ids: string[]) {
  for (const id of ids) fake.verdicts.set(`sha-${id}`, true);
}

describe("changing the case", () => {
  it("lines the case up again when a change calls for it", async () => {
    const { fake, store } = setup();
    checked(fake, ["a", "b", "c"]);
    store.adopt(caseOf(["a", "b", "c"]));

    fake.next = caseOf(["a", "b"], { needs_import: true });
    await store.remove("c");
    expect(fake.calls).toEqual(["remove c", "resume"]);
    expect(store.state.view?.importing).toBe(true);

    fake.emit({ kind: "finished", view: caseOf(["a", "b"]) });
    fake.calls = [];
    fake.next = caseOf(["a", "b"], { needs_import: true });
    await store.place("b", 1.5);
    expect(fake.calls).toEqual(["place b 1.5", "resume"]);
  });

  it("does not import after a change that leaves the case lined up", async () => {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    store.adopt(caseOf(["a"]));
    fake.next = caseOf(["a"]);
    await store.setClock({ source_id: "a", local_s: 1, at: "2020-01-01T00:00:00" });
    expect(fake.calls).toEqual(["clock"]);
    expect(store.state.view).toBe(fake.next);
  });

  it("shows why a change failed and keeps the case as it was", async () => {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    const view = caseOf(["a"]);
    store.adopt(view);
    fake.removeVideo = () => Promise.reject("It is busy.");
    await store.remove("a");
    expect(store.state.error).toBe("It is busy.");
    expect(store.state.view).toBe(view);
    store.dismissError();
    expect(store.state.error).toBeNull();
  });

  it("drops an answer about a case that has been closed", async () => {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    store.adopt(caseOf(["a"]));
    const answer = deferred<CaseView>();
    fake.removeVideo = () => answer.promise;
    const removing = store.remove("a");
    store.close();
    answer.resolve(caseOf([], { needs_import: true }));
    await removing;
    expect(store.state.view).toBeNull();
    expect(fake.calls).toEqual(["close"]);
  });
});

describe("importing", () => {
  it("adds only the videos among the files given", async () => {
    const { fake, store } = setup(caseOf([], { needs_import: true }));
    await store.addVideos(["/x/one.mp4", "/x/notes.txt", "/x/two.MOV"]);
    expect(fake.calls).toEqual(["add /x/one.mp4,/x/two.MOV"]);
    expect(store.state.error).toMatch(/1/);

    fake.calls = [];
    await store.addVideos(["/x/more.txt"]);
    expect(fake.calls).toEqual([]);
  });

  it("starts nothing while an import runs", async () => {
    const { fake, store } = setup(caseOf(["a"], { importing: true }));
    await store.addVideos(["/x/one.mp4"]);
    await store.resume();
    expect(fake.calls).toEqual([]);
  });

  it("follows progress and takes the case as the import leaves it", async () => {
    const { fake, store } = setup(caseOf(["a"], { needs_import: true }));
    checked(fake, ["a"]);
    await store.resume();
    fake.emit({ kind: "progress", stage: "decode", source_id: "a", done: 1, total: 4 });
    expect(store.state.progress?.done).toBe(1);

    store.stop();
    expect(store.state.stopping).toBe(true);
    expect(fake.calls).toContain("cancel");

    const left = caseOf(["a"], { needs_import: true });
    fake.emit({ kind: "cancelled", view: left });
    expect(store.state).toMatchObject({ view: left, progress: null, stopping: false, error: null });

    fake.emit({ kind: "failed", message: "no room", view: null });
    expect(store.state.error).toMatch(/no room/);
    expect(store.state.view).toBe(left);
  });
});

describe("what this computer can show", () => {
  it("tries each new video once, one at a time", async () => {
    const { fake, store } = setup();
    const first = deferred<Probe>();
    fake.probes.set("/videos/a.mp4", first.promise);
    store.adopt(caseOf(["a", "b"]));
    await settle();
    expect(fake.calls).toEqual(["probe /videos/a.mp4"]);
    expect(store.picture("a")).toBe("checking");
    expect(store.picture("b")).toBe("unchecked");

    first.resolve({ ok: true, detail: "1280x720" });
    await settle();
    expect(fake.calls).toEqual(["probe /videos/a.mp4", "probe /videos/b.mp4"]);
    expect(store.picture("a")).toBe("fine");
    expect(store.picture("b")).toBe("fine");
    expect(store.state.work).toBeNull();

    // Known from now on: opening the case again tries nothing.
    fake.calls = [];
    store.adopt(caseOf(["a", "b"]));
    await settle();
    expect(fake.calls).toEqual([]);
  });

  it("waits until the case is lined up", async () => {
    const { fake } = setup(caseOf(["a"], { needs_import: true }));
    await settle();
    expect(fake.calls).toEqual([]);
    fake.emit({ kind: "finished", view: caseOf(["a"]) });
    await settle();
    expect(fake.calls).toEqual(["probe /videos/a.mp4"]);
  });

  it("makes a playback copy of a video with no picture", async () => {
    const { fake, store } = setup();
    fake.probes.set("/videos/a.mp4", Promise.resolve({ ok: false, detail: "picture size 0x0" }));
    const copy = deferred<CaseView>();
    fake.copies.set("a", copy.promise);
    store.adopt(caseOf(["a"]));
    await settle();
    expect(fake.calls).toEqual(["probe /videos/a.mp4", "copy a null"]);
    expect(store.picture("a")).toEqual({ copying: 0 });
    fake.copied("a", 0.4);
    expect(store.picture("a")).toEqual({ copying: 0.4 });

    const made = caseOf(["a"]);
    made.files.a = { present: true, play_path: "/cases/one/derived/playback/a.mp4", uses_copy: true };
    copy.resolve(made);
    await settle();
    expect(store.state.view).toBe(made);
    expect(store.picture("a")).toBe("fine");
    expect(fake.notes[0]).toMatch(/a: NO PICTURE \(picture size 0x0\)/);
  });

  it("says so when the copy cannot be made, and does not try again", async () => {
    const { fake, store } = setup();
    fake.probes.set("/videos/a.mp4", Promise.resolve({ ok: false, detail: "error 4" }));
    fake.copies.set("a", Promise.reject("No encoder."));
    store.adopt(caseOf(["a"]));
    await settle();
    expect(store.state.error).toMatch(/a\.mp4.*No encoder\. \(error 4\)/);
    expect(store.picture("a")).toBe("none");
    expect(fake.calls).toEqual(["probe /videos/a.mp4", "copy a null"]);
  });

  it("tries again once the window is looked at, if it could not tell", async () => {
    const { fake, store } = setup();
    fake.probes.set("/videos/a.mp4", Promise.resolve({ ok: null, detail: "window not in view" }));
    store.adopt(caseOf(["a"]));
    await settle();
    expect(fake.verdicts.size).toBe(0);
    expect(fake.calls).toEqual(["probe /videos/a.mp4"]);

    fake.probes.delete("/videos/a.mp4");
    fake.inView.resolve();
    await settle();
    expect(fake.calls).toEqual(["probe /videos/a.mp4", "probe /videos/a.mp4"]);
    expect(store.picture("a")).toBe("fine");
  });

  it("forgets a look at a case that has been closed", async () => {
    const { fake, store } = setup();
    const look = deferred<Probe>();
    fake.probes.set("/videos/a.mp4", look.promise);
    store.adopt(caseOf(["a"]));
    await settle();
    store.close();
    look.resolve({ ok: false, detail: "picture size 0x0" });
    await settle();
    expect(fake.verdicts.size).toBe(0);
    expect(fake.calls).toEqual(["probe /videos/a.mp4", "close"]);
    expect(store.state.work).toBeNull();
  });

  it("makes the copies asked for one after another and stops at a failure", async () => {
    const { fake, store } = setup();
    checked(fake, ["a", "b", "c"]);
    store.adopt(caseOf(["a", "b", "c"]));
    fake.next = caseOf(["a", "b", "c"]);
    fake.copies.set("b", Promise.reject("Stopped."));
    await store.makeCopies(["a", "b", "c"], 360);
    expect(fake.calls).toEqual(["copy a 360", "copy b 360"]);
    expect(store.state.error).toMatch(/b\.mp4.*Stopped\./);
    expect(store.state.work).toBeNull();
  });
});
