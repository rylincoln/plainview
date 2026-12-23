import { expect, test } from "vitest";
import type { Line } from "./api";
import { fold, hasWork, lineAt, matches, picked, placed, secondsLeft, totals, transcribedFor } from "./transcript";

const line = (first: number, end: number, start_s: number, end_s: number, text: string): Line => ({
  first,
  end,
  start_s,
  end_s,
  text,
  words: text.split(" "),
  machine_text: text,
  edited: false,
  speaker: null,
  low: false,
});
const heard: Line[] = [
  line(0, 2, 1, 3, "Good evening."),
  line(2, 5, 5, 6, "Señor, ¿dónde  vive?"),
  line(5, 10, 10, 12, "Step out of the car."),
];
// Starts 90 s into the timeline and runs a little fast.
const cam = { id: "b", label: "b", offset: 90, rate: 1.001, duration: 100 };
const lines = placed(heard, cam);

test("lines are placed on the timeline by their camera", () => {
  expect(lines[0].start).toBeCloseTo(90 + 1 / 1.001, 9);
  expect(lines[2].stop).toBeCloseTo(90 + 12 / 1.001, 9);
  expect(lines[1].first).toBe(2);
});

test("a shift-click picks the lines from the one picked before", () => {
  expect(picked(heard, 0, 5)).toEqual([0, 2, 5]);
  expect(picked(heard, 5, 2)).toEqual([2, 5]);
  expect(picked(heard, 2, 2)).toEqual([2]);
  // The line picked before has since been joined to another.
  expect(picked(heard, 3, 5)).toEqual([5]);
  expect(picked(heard, 0, 4)).toEqual([]);
});

test("corrections and labels count as the reviewer's work", () => {
  expect(hasWork(heard)).toBe(false);
  expect(hasWork([{ ...heard[0], edited: true }])).toBe(true);
  expect(hasWork([{ ...heard[0], speaker: "s1" }])).toBe(true);
});

test("the current line is the one being said, or the last one that was", () => {
  expect(lineAt(lines, 0)).toBe(-1);
  expect(lineAt(lines, 90.5)).toBe(-1);
  expect(lineAt(lines, 91.5)).toBe(0);
  expect(lineAt(lines, 94)).toBe(0);
  expect(lineAt(lines, 95.5)).toBe(1);
  expect(lineAt(lines, 500)).toBe(2);
  expect(lineAt([], 5)).toBe(-1);
});

test("search ignores case, accents and spacing", () => {
  expect(fold("  Señor,  ¿DÓNDE vive? ")).toBe("senor, ¿donde vive?");
  expect(matches(lines, "donde vive")).toEqual([1]);
  expect(matches(lines, "E")).toEqual([0, 1, 2]);
  expect(matches(lines, "  ")).toEqual([]);
  expect(matches(lines, "licence")).toEqual([]);
});

test("cameras that carry one recording share its transcript", () => {
  const sync = {
    reference_id: "a",
    placements: [],
    tracks: [
      { id: "a", source_ids: ["a", "c"], offset_s: 0, rate: 1, loudness: "" },
      { id: "b", source_ids: ["b"], offset_s: 0, rate: 1, loudness: "" },
    ],
  };
  const tracks = [
    { source_id: "c", done_s: 5, total_s: 10, complete: false },
    { source_id: "b", done_s: 0, total_s: 10, complete: false },
  ];
  expect(transcribedFor(sync, tracks, "a")).toBe("c");
  expect(transcribedFor(sync, tracks, "b")).toBe("b");
  expect(transcribedFor(sync, [], "a")).toBeNull();
  expect(transcribedFor(null, tracks, "a")).toBeNull();
  expect(totals(tracks)).toEqual({ done: 5, total: 20 });
});

test("time left is judged from the work done so far", () => {
  const start = { atMs: 1000, done: 100 };
  expect(secondsLeft(start, { atMs: 1000, done: 100 }, 1000)).toBeNull();
  expect(secondsLeft(start, { atMs: 5000, done: 100 }, 1000)).toBeNull();
  // 300 s of audio in 10 s: thirty times as fast as it plays.
  expect(secondsLeft(start, { atMs: 11000, done: 400 }, 1000)).toBeCloseTo(20, 9);
  expect(secondsLeft(start, { atMs: 11000, done: 1000 }, 1000)).toBe(0);
});
