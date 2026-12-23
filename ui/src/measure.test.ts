import { describe, expect, it, test } from "vitest";
import { type Measured, reportText, type Sample, summarise, troubleWatch } from "./measure";

const cameras = [
  { label: "Camera 1 (1280x720)", picture: true, fps: 30 },
  { label: "Camera 2 (704x480)", picture: true, fps: 29.5 },
];

/** Samples at 10 a second; `spreadAt` gives the spread at each time. */
function run(spreadAt: (t: number) => number | null, cams = cameras): Measured {
  const samples: Sample[] = [];
  for (let i = 0; i < 280; i++) samples.push({ t: i / 10, spread: spreadAt(i / 10) });
  return { samples, jumpAt: 14, cameras: cams };
}

test("a good run passes", () => {
  const s = summarise(
    run((t) => (t < 1 ? 0.3 : t >= 14 && t < 14.3 ? null : t >= 14.3 && t < 14.6 ? 0.12 : 0.02)),
  );
  expect(s.passed).toBe(true);
  expect(s.steadyMedianMs).toBeCloseTo(20, 6);
  expect(s.steadyMaxMs).toBeCloseTo(20, 6);
  expect(s.settleS).toBeCloseTo(0.6, 6);
});

test("cameras that stay apart fail", () => {
  const s = summarise(run(() => 0.08));
  expect(s.passed).toBe(false);
  expect(s.steady95Ms).toBeCloseTo(80, 6);
  expect(s.settleS).toBeNull();
});

test("a slow recovery from the jump fails", () => {
  const s = summarise(run((t) => (t >= 14 && t < 15.5 ? 0.2 : 0.01)));
  expect(s.settleS).toBeCloseTo(1.5, 6);
  expect(s.passed).toBe(false);
});

test("a camera that never settles during steady playback counts against it", () => {
  const s = summarise(run((t) => (t > 5 && t < 8 ? null : 0.01)));
  expect(s.passed).toBe(false);
  expect(s.steadyMaxMs).toBe(Number.POSITIVE_INFINITY);
});

test("a missing picture or a low frame rate fails", () => {
  const blank = [{ ...cameras[0], picture: false }, cameras[1]];
  expect(summarise(run(() => 0.01, blank)).passed).toBe(false);
  const slow = [{ ...cameras[0], fps: 12 }, cameras[1]];
  expect(summarise(run(() => 0.01, slow)).passed).toBe(false);
  expect(summarise(run(() => 0.01)).passed).toBe(true);
});

test("no samples is not a pass", () => {
  expect(summarise({ samples: [], jumpAt: 14, cameras }).passed).toBe(false);
});

test("the report reads as plain text", () => {
  const m = run(() => 0.02, [cameras[0], { ...cameras[1], picture: false }]);
  const text = reportText(m, summarise(m), { System: "test" });
  expect(text).toContain("DID NOT PASS");
  expect(text).toContain("median 20 ms");
  expect(text).toContain("Back together after a jump: 0.00 s");
  expect(text).toContain("Camera 1 (1280x720): 30.0 frames a second");
  expect(text).toContain("Camera 2 (704x480): NO PICTURE");
  expect(text).toContain("System: test");
});

describe("trouble while watching", () => {
  /** Feeds `frames` readings and says whether any of them raised trouble. */
  const feed = (watch: (apart: number | null) => boolean, frames: number, apart: (i: number) => number | null) =>
    Array.from({ length: frames }, (_, i) => watch(apart(i))).some(Boolean);

  it("is raised when the cameras are apart for much of a stretch", () => {
    const watch = troubleWatch();
    expect(feed(watch, 60 + 600, (i) => (i % 2 ? 0.3 : 0.01))).toBe(true);
  });

  it("is not raised by playback that mostly keeps together", () => {
    const watch = troubleWatch();
    expect(feed(watch, 60 + 1800, (i) => (i % 10 ? 0.02 : 0.3))).toBe(false);
  });

  it("does not hold starts, jumps or pauses against playback", () => {
    // A jump every half second: apart after each one, then nothing to judge.
    expect(feed(troubleWatch(), 6000, (i) => (i % 30 === 0 ? null : 0.3))).toBe(false);
    // The count carries on over a pause.
    const watch = troubleWatch();
    expect(feed(watch, 60 + 400, () => 0.3)).toBe(false);
    expect(feed(watch, 100, () => null)).toBe(false);
    expect(feed(watch, 60 + 199, () => 0.3)).toBe(false);
    expect(watch(0.3)).toBe(true);
  });
});
