import { expect, test } from "vitest";
import type { Flag } from "./api";
import { anchorFor, fileName, placedFlags } from "./flags";

const cams = [
  { id: "dash", label: "dash.mp4", offset: 0, rate: 1, duration: 300 },
  { id: "body", label: "body.mp4", offset: 90, rate: 1.001, duration: 100 },
];
const flag = (id: string, source_id: string, local_s: number): Flag => ({ id, source_id, local_s, note: "", created: "" });

test("flags are put on the timeline by where their video sits, in order", () => {
  const placed = placedFlags([flag("f1", "dash", 200), flag("f2", "gone", 1), flag("f3", "body", 10)], cams);
  expect(placed.map((p) => p.flag.id)).toEqual(["f3", "f1", "f2"]);
  expect(placed[0].T).toBeCloseTo(90 + 10 / 1.001, 9);
  expect(placed[1].T).toBe(200);
  expect(placed[2].T).toBeNull();
  expect(placedFlags([flag("a", "gone", 1), flag("b", "gone", 0)], cams).map((p) => p.flag.id)).toEqual(["a", "b"]);
});

test("a flag is kept against the video being listened to, if it was recording", () => {
  expect(anchorFor(cams, "body", 100)).toEqual({ sourceId: "body", local: expect.closeTo(10.01, 9) });
  // The body camera had not started: the first that was recording.
  expect(anchorFor(cams, "body", 50)).toEqual({ sourceId: "dash", local: 50 });
  expect(anchorFor(cams, null, 100)?.sourceId).toBe("dash");
  expect(anchorFor(cams, "dash", 400)).toBeNull();
  expect(anchorFor([], "dash", 0)).toBeNull();
});

test("a name for a file has nothing a file system would refuse", () => {
  expect(fileName('Stop on 5th/Main: "the" case?')).toBe("Stop on 5th Main the case");
  expect(fileName("..hidden")).toBe("hidden");
  expect(fileName(" / ")).toBe("export");
  expect(fileName("x".repeat(300))).toHaveLength(120);
});
