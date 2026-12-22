import { describe, expect, test } from "vitest";
import {
  type Camera,
  clockAt,
  hms,
  inRange,
  localAt,
  manualOffsetFor,
  signedSeconds,
  stripColumns,
  timelineAt,
  totalLength,
} from "./timeline";

const cam = (id: string, offset: number, duration = 100, rate = 1): Camera => ({
  id,
  label: id,
  offset,
  rate,
  duration,
});

describe("timeline rule", () => {
  test("local and timeline time are inverse, with a rate", () => {
    const c = cam("a", 90.63, 5000, 1.00005);
    expect(localAt(c, 90.63)).toBe(0);
    for (const t of [0, 90.63, 1234.5, 4999]) {
      expect(timelineAt(c, localAt(c, t))).toBeCloseTo(t, 9);
    }
    // A camera whose clock runs fast has more local time per timeline second.
    expect(localAt(c, 90.63 + 1000)).toBeCloseTo(1000.05, 9);
  });

  test("a camera is in range from its start to just before its end", () => {
    const c = cam("a", 10, 100);
    expect(inRange(c, 9.99)).toBe(false);
    expect(inRange(c, 10)).toBe(true);
    expect(inRange(c, 109.9)).toBe(true);
    expect(inRange(c, 109.96)).toBe(false);
  });

  test("the timeline ends when the last camera stops", () => {
    expect(totalLength([cam("a", 0, 100), cam("b", 50, 80), cam("c", 0, 100, 2)])).toBe(130);
    expect(totalLength([])).toBe(0);
  });
});

describe("formatting", () => {
  test("hms rounds down and does not go negative", () => {
    expect(hms(0)).toBe("0:00:00");
    expect(hms(59.99)).toBe("0:00:59");
    expect(hms(3725)).toBe("1:02:05");
    expect(hms(-3)).toBe("0:00:00");
  });

  test("signed seconds", () => {
    expect(signedSeconds(90.634)).toBe("+90.63 s");
    expect(signedSeconds(-0.5)).toBe("−0.50 s");
    expect(signedSeconds(-0.001)).toBe("+0.00 s");
  });
});

describe("clock time", () => {
  const cams = [cam("a", 0), cam("b", 90)];
  const reading = { cameraId: "b", local: 10, at: "2024-02-28T23:59:50" };

  test("follows the timeline from the frame that was read", () => {
    expect(clockAt(reading, cams, 100)).toBe("2024-02-28 23:59:50");
    expect(clockAt(reading, cams, 110)).toBe("2024-02-29 00:00:00");
    expect(clockAt(reading, cams, 0)).toBe("2024-02-28 23:58:10");
    expect(clockAt(reading, cams, 100.9)).toBe("2024-02-28 23:59:50");
  });

  test("is unknown for a camera that is gone or a time that is not one", () => {
    expect(clockAt({ ...reading, cameraId: "c" }, cams, 0)).toBeNull();
    expect(clockAt({ ...reading, at: "23:59" }, cams, 0)).toBeNull();
  });
});

test("a hand-set start is stored relative to the first camera", () => {
  expect(manualOffsetFor(cam("first", 0), 12.5)).toBe(12.5);
  expect(manualOffsetFor(cam("first", 90), 12.5)).toBe(-77.5);
});

describe("activity strip", () => {
  test("takes the loudest second under each column", () => {
    expect(stripColumns("0123456789", 0, 1, 10, 5)).toEqual([2, 4, 6, 8, 9]);
  });

  test("is empty before a track starts and after it ends", () => {
    expect(stripColumns("55", 4, 1, 8, 4)).toEqual([5, 5, 5, -1].map((v, i) => (i < 1 ? -1 : v)));
    expect(stripColumns("", 0, 1, 8, 2)).toEqual([-1, -1]);
  });
});
