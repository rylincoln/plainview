import { expect, test } from "vitest";
import type { Transcript } from "./api";
import { fold, lineAt, linesOf, matches, secondsLeft, totals, transcribedFor } from "./transcript";

const transcript: Transcript = {
  source_id: "b",
  model: "m",
  language: "en",
  done_samples: 0,
  complete: true,
  segments: [
    { start_s: 1, end_s: 3, text: "Good evening.", confidence: 0.9, words: [] },
    { start_s: 5, end_s: 6, text: "Señor, ¿dónde  vive?", confidence: 0.4, words: [] },
    { start_s: 10, end_s: 12, text: "Step out of the car.", confidence: 0.8, words: [] },
  ],
};
// Starts 90 s into the timeline and runs a little fast.
const cam = { id: "b", label: "b", offset: 90, rate: 1.001, duration: 100 };
const lines = linesOf(transcript, cam);

test("lines are placed on the timeline by their camera", () => {
  expect(lines[0].start).toBeCloseTo(90 + 1 / 1.001, 9);
  expect(lines[2].end).toBeCloseTo(90 + 12 / 1.001, 9);
  expect(lines.map((l) => l.low)).toEqual([false, true, false]);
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
