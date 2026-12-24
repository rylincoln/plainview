import { describe, expect, it } from "vitest";
import type {
  Aside,
  CaseView,
  Flag,
  ImportEvent,
  Line,
  ModelView,
  QuoteNow,
  SourceFile,
  SpeechEvent,
  SpeechView,
  Weighed,
} from "./api";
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
  speech: SpeechView = { running: false, tracks: [] };
  made = new Map<string, Line[]>();
  /** What the next change to a transcript answers with, when the test decides. */
  review: Promise<Line[]> | null = null;
  chosen: string | null = null;
  offered: ModelView[] = [];
  clock = 0;
  private speechHandler: (event: SpeechEvent) => void = () => {};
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
  setLanguage = (language: string | null) => this.answer(`language ${language}`);
  transcription = async () => this.speech;
  lines = async (id: string) => this.made.get(id) ?? [];
  private reviewed(call: string, id: string): Promise<Line[]> {
    this.calls.push(call);
    return this.review ?? Promise.resolve(this.made.get(id) ?? []);
  }
  editLine = (id: string, first: number, text: string | null) => this.reviewed(`edit ${id} ${first} ${text}`, id);
  labelLines = (id: string, firsts: number[], speaker: string | null) =>
    this.reviewed(`label ${id} ${firsts.join(",")} ${speaker}`, id);
  splitLine = (id: string, first: number, before: number) => this.reviewed(`split ${id} ${first} ${before}`, id);
  mergeLine = (id: string, first: number) => this.reviewed(`merge ${id} ${first}`, id);
  aside: Promise<Aside[]> = Promise.resolve([]);
  weighed: Weighed = { fits: 1, shaped: 0, unchecked: 0, left: [], replaces: false };
  setAside = (_id: string) => this.aside;
  weighSetAside = async (id: string, name: string) => {
    this.calls.push(`weigh ${id} ${name}`);
    return this.weighed;
  };
  putBack = async (id: string, name: string) => ({
    done: this.weighed,
    lines: await this.reviewed(`put back ${id} ${name}`, id),
  });
  addSpeaker = (name: string) => this.answer(`add speaker ${name}`);
  renameSpeaker = (id: string, name: string) => this.answer(`rename speaker ${id} ${name}`);
  removeSpeaker = (id: string) => this.answer(`remove speaker ${id}`);
  quoted: Record<string, QuoteNow> = {};
  addFlag = (sourceId: string, localS: number, note: string, line: { source_id: string; first: number } | null) =>
    this.answer(`flag ${sourceId} ${localS} ${note} ${line ? line.first : "-"}`);
  setFlagNote = (id: string, note: string) => this.answer(`note ${id} ${note}`);
  removeFlag = (id: string) => this.answer(`unflag ${id}`);
  quotes = async () => {
    this.calls.push("quotes");
    return this.quoted;
  };
  startTranscription = async (model: string) => void this.calls.push(`transcribe ${model}`);
  stopTranscription = async () => void this.calls.push("stop speech");
  dropTranscript = async (id: string) => {
    this.calls.push(`drop transcript ${id}`);
    return this.speech;
  };
  settings = async () => ({ ffmpeg_dir: null, model: this.chosen, check_updates: null });
  models = async () => this.offered;
  onSpeech = (handler: (event: SpeechEvent) => void) => {
    this.speechHandler = handler;
    return () => {};
  };
  now = () => this.clock;
  say(event: SpeechEvent) {
    this.speechHandler(event);
  }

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

describe("transcripts", () => {
  const track = (done_s: number, id = "a") => ({ source_id: id, done_s, total_s: 600, complete: done_s >= 600 });
  const linesOf = (count: number, change: Partial<Line> = {}): Line[] =>
    Array.from({ length: count }, (_, i) => ({
      first: i,
      end: i + 1,
      start_s: i,
      end_s: i + 1,
      text: `line ${i}`,
      words: ["line", `${i}`],
      machine_text: `line ${i}`,
      edited: false,
      speaker: null,
      low: false,
      ...change,
    }));
  const fast: ModelView = { id: "fast", size_bytes: 1, present: true, recommended: true };

  function ready(change: (fake: Fake) => void) {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    change(fake);
    store.adopt(caseOf(["a"]));
    return { fake, store };
  }

  it("are read when a case is opened, and nothing starts without a chosen model", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(300)] };
      fake.made.set("a", linesOf(2));
      fake.offered = [fast];
    });
    await settle();
    expect(store.state.speech).toMatchObject({ running: false, tracks: [track(300)] });
    expect(store.state.lines.a).toHaveLength(2);
    expect(fake.calls).toEqual([]);
  });

  it("are carried on with the chosen model once the case is lined up", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(300)] };
      fake.offered = [fast];
      fake.chosen = "fast";
    });
    await settle();
    expect(fake.calls).toEqual(["transcribe fast"]);
    expect(store.state.speech).toMatchObject({ running: true, loading: true });
  });

  it("are not started for a model that is not on this computer, or when all is done", async () => {
    const absent = ready((fake) => {
      fake.speech = { running: false, tracks: [track(0)] };
      fake.offered = [{ ...fast, present: false }];
      fake.chosen = "fast";
    });
    await settle();
    expect(absent.fake.calls).toEqual([]);

    const done = ready((fake) => {
      fake.speech = { running: false, tracks: [track(600)] };
      fake.offered = [fast];
      fake.chosen = "fast";
    });
    await settle();
    expect(done.fake.calls).toEqual([]);
  });

  it("grow as pieces are finished, with a guess at the time left", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(0)] };
    });
    await settle();
    fake.clock = 1000;
    await store.transcribe("fast");
    fake.say({ kind: "loading" });
    expect(store.state.speech?.leftS).toBeNull();

    // Five minutes of audio in ten seconds leaves ten seconds for the rest.
    fake.clock = 11000;
    fake.made.set("a", linesOf(3));
    fake.say({ kind: "progress", source_id: "a", tracks: [track(300)] });
    await settle();
    expect(store.state.speech).toMatchObject({ running: true, loading: false });
    expect(store.state.speech?.leftS).toBeCloseTo(10, 6);
    expect(store.state.lines.a).toHaveLength(3);

    fake.say({ kind: "finished", tracks: [track(600)] });
    expect(store.state.speech).toMatchObject({ running: false, leftS: null });
  });

  it("stay stopped once stopped, until asked for again", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(0)] };
      fake.offered = [fast];
      fake.chosen = "fast";
    });
    await settle();
    store.stopSpeech();
    fake.say({ kind: "stopped" });
    expect(store.state.speech?.running).toBe(false);

    // A change to the case does not start it again.
    fake.calls = [];
    fake.next = caseOf(["a"]);
    await store.setLanguage("es");
    await settle();
    expect(fake.calls).toEqual(["language es"]);

    await store.transcribe("fast");
    expect(fake.calls).toContain("transcribe fast");
  });

  it("say why they failed and are not tried again unasked", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(0)] };
      fake.offered = [fast];
      fake.chosen = "fast";
    });
    await settle();
    fake.say({ kind: "failed", message: "bad model file" });
    expect(store.state.error).toMatch(/bad model file/);
    expect(store.state.speech?.running).toBe(false);

    fake.calls = [];
    fake.emit({ kind: "finished", view: caseOf(["a"]) });
    await settle();
    expect(fake.calls).toEqual([]);
  });

  it("can be thrown away to be made again", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(600)] };
      fake.made.set("a", linesOf(2));
    });
    await settle();
    fake.speech = { running: false, tracks: [track(0)] };
    await store.redoTranscript("a");
    expect(fake.calls).toEqual(["drop transcript a"]);
    expect(store.state.lines).toEqual({});
    expect(store.state.speech?.tracks[0].done_s).toBe(0);
  });
  it("show a correction once it is made, and stay as they were if it fails", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(600)] };
      fake.made.set("a", linesOf(2));
    });
    await settle();
    fake.calls = [];

    fake.review = Promise.resolve(linesOf(2, { edited: true }));
    expect(await store.editLine("a", 0, "Line nought")).toBe(true);
    expect(await store.labelLines("a", [0, 1], "s1")).toBe(true);
    expect(await store.splitLine("a", 0, 1)).toBe(true);
    expect(await store.mergeLine("a", 0)).toBe(true);
    expect(fake.calls).toEqual(["edit a 0 Line nought", "label a 0,1 s1", "split a 0 1", "merge a 0"]);
    expect(store.state.lines.a[0].edited).toBe(true);

    const before = store.state.lines;
    fake.review = Promise.reject("no line begins at word 9");
    expect(await store.editLine("a", 9, "x")).toBe(false);
    expect(store.state.lines).toBe(before);
    expect(store.state.error).toMatch(/word 9/);
  });

  it("puts set-aside work back and shows the lines it leaves", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(600)] };
      fake.made.set("a", linesOf(2));
    });
    await settle();
    fake.calls = [];
    fake.aside = Promise.resolve([{ name: "a.1.set-aside.json", when: "2026-01-02T03:04:05Z", lines: 1 }]);

    expect((await store.setAside("a")).map((a) => a.lines)).toEqual([1]);
    expect(await store.weighSetAside("a", "a.1.set-aside.json")).toEqual(fake.weighed);
    // Weighing changes nothing that is shown.
    expect(store.state.lines.a[0].edited).toBe(false);

    fake.review = Promise.resolve(linesOf(2, { edited: true }));
    expect(await store.putBack("a", "a.1.set-aside.json")).toEqual(fake.weighed);
    expect(fake.calls).toEqual(["weigh a a.1.set-aside.json", "put back a a.1.set-aside.json"]);
    expect(store.state.lines.a[0].edited).toBe(true);

    // Refused: nothing is said to have gone back, and a list that cannot be read is empty.
    fake.review = Promise.reject("none of that work fits");
    expect(await store.putBack("a", "a.1.set-aside.json")).toBeNull();
    expect(store.state.error).toMatch(/none of that work/);
    fake.aside = Promise.reject("unreadable");
    expect(await store.setAside("a")).toEqual([]);
  });

  it("do not go back to an older answer that comes late", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: true, tracks: [track(300)] };
      fake.made.set("a", linesOf(2));
    });
    await settle();

    // A piece is finished and its lines are asked for, slowly.
    const slow = deferred<Line[]>();
    fake.lines = () => slow.promise;
    fake.say({ kind: "progress", source_id: "a", tracks: [track(600)] });
    // Meanwhile a correction is made and answered.
    fake.review = Promise.resolve(linesOf(3, { edited: true }));
    await store.editLine("a", 0, "x");
    slow.resolve(linesOf(3));
    await settle();
    expect(store.state.lines.a[0].edited).toBe(true);
  });

  it("are read again when the speakers change", async () => {
    const { fake, store } = ready((fake) => {
      fake.speech = { running: false, tracks: [track(600)] };
      fake.made.set("a", linesOf(1, { speaker: "s1" }));
    });
    await settle();
    fake.made.set("a", linesOf(1));
    fake.next = caseOf(["a"]);
    expect(await store.removeSpeaker("s1")).toBe(true);
    await settle();
    expect(fake.calls).toContain("remove speaker s1");
    expect(store.state.lines.a[0].speaker).toBeNull();
  });
});

describe("flags", () => {
  const flagOf = (id: string, quoted: boolean): Flag => ({
    id,
    source_id: "a",
    local_s: 5,
    note: "",
    created: "",
    ...(quoted ? { quote: { source_id: "a", first: 0, end: 2, text: "as flagged" } } : {}),
  });
  const withFlags = (flags: Flag[]): CaseView => {
    const view = caseOf(["a"]);
    return { ...view, case: { ...view.case, flags } };
  };

  it("are made, noted and removed through the case, and a new one is named", async () => {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    store.adopt(caseOf(["a"]));
    await settle();
    fake.calls = [];

    fake.next = withFlags([flagOf("f1", false), flagOf("f2", false)]);
    expect(await store.flag("a", 5, "Look", null)).toBe("f2");
    expect(await store.noteFlag("f2", "Look again")).toBe(true);
    fake.next = withFlags([flagOf("f1", false)]);
    expect(await store.unflag("f2")).toBe(true);
    expect(fake.calls).toEqual(["flag a 5 Look -", "note f2 Look again", "unflag f2"]);
    expect(store.state.view?.case.flags).toHaveLength(1);
  });

  it("show their quotes as the lines now read", async () => {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    fake.quoted = { f1: { text: "as flagged", corrected: false } };
    store.adopt(withFlags([flagOf("f1", true)]));
    await settle();
    expect(store.state.quotes.f1.text).toBe("as flagged");

    // The line is corrected, and the quote is read again.
    fake.quoted = { f1: { text: "as corrected", corrected: true } };
    await store.editLine("a", 0, "as corrected");
    await settle();
    expect(store.state.quotes.f1).toEqual({ text: "as corrected", corrected: true });

    // With no quoting flag left there is nothing to ask for.
    fake.calls = [];
    fake.next = withFlags([]);
    await store.unflag("f1");
    await settle();
    expect(fake.calls).not.toContain("quotes");
    expect(store.state.quotes).toEqual({});
  });

  it("answer null when a flag could not be made", async () => {
    const { fake, store } = setup();
    checked(fake, ["a"]);
    store.adopt(caseOf(["a"]));
    await settle();
    fake.addFlag = () => Promise.reject("9 s is not a moment in a.mp4");
    expect(await store.flag("a", 9, "", null)).toBeNull();
    expect(store.state.error).toMatch(/not a moment/);
  });
});
