import { expect, test } from "vitest";
import type { CaseView, Placement, SourceFile } from "./api";
import { camerasOf, firstToHear, isVideoName } from "./cameras";

const source = (id: string, has_audio = true): SourceFile => ({
  id,
  path: `/videos/${id}.mp4`,
  file_name: `${id}.mp4`,
  size_bytes: 1,
  sha256: "",
  duration_s: 100,
  width: 640,
  height: 480,
  has_audio,
});

const placement = (source_id: string, offset_s: number, rate = 1): Placement => ({
  source_id,
  offset_s,
  rate,
  synced_via: null,
  confidence_z: null,
  quality: "good",
  drift_status: "steady",
  track_id: source_id,
});

const view = (sources: SourceFile[], placements: Placement[] | null): CaseView => ({
  dir: "/case",
  case: {
    name: "Test",
    created: "",
    sources,
    sync: placements && { reference_id: sources[0].id, placements, tracks: [] },
    manual_offsets: {},
  },
  files: {},
  importing: false,
  needs_import: false,
});

test("video names are told by their extension", () => {
  for (const name of ["a.mp4", "/x/y/B.MOV", "C:\\clips\\d.Mkv", "e.tar.avi"]) {
    expect(isVideoName(name)).toBe(true);
  }
  for (const name of ["notes.txt", "mp4", "/x.mp4/readme", ".mp4", "/x/.mov", "a.mp4.part"]) {
    expect(isVideoName(name)).toBe(false);
  }
});

test("cameras come from the sync, in the order the videos were added", () => {
  const v = view([source("a"), source("b")], [placement("b", 90.63, 1.00005), placement("a", 0)]);
  expect(camerasOf(v)).toEqual([
    { id: "a", label: "a.mp4", offset: 0, rate: 1, duration: 100 },
    { id: "b", label: "b.mp4", offset: 90.63, rate: 1.00005, duration: 100 },
  ]);
});

test("a case that is not synced has no cameras", () => {
  expect(camerasOf(view([source("a")], null))).toEqual([]);
});

test("the first camera with sound is the one heard", () => {
  const sources = [source("a", false), source("b"), source("c")];
  const cams = camerasOf(view(sources, sources.map((s) => placement(s.id, 0))));
  expect(firstToHear(sources, cams)).toBe("b");
  expect(firstToHear([source("a", false)], cams)).toBe("a");
  expect(firstToHear([], [])).toBeNull();
});
