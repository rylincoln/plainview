import { describe, expect, test } from "vitest";
import { follow, leaderMustSeek, spread } from "./follow";

const factor = (errorS: number) => {
  const c = follow(errorS, false);
  if (c.seek) throw new Error("seek");
  return c.factor;
};

describe("follow", () => {
  test("leaves a camera alone when it is in step", () => {
    expect(factor(0)).toBe(1);
    expect(factor(0.008)).toBe(1);
    expect(factor(-0.008)).toBe(1);
  });

  test("slows a camera that is ahead and speeds one that is behind", () => {
    expect(factor(0.04)).toBeCloseTo(0.9, 9);
    expect(factor(-0.04)).toBeCloseTo(1.1, 9);
    expect(factor(0.012)).toBeCloseTo(0.97, 9);
  });

  test("never changes speed by more than a quarter", () => {
    expect(factor(0.24)).toBeCloseTo(0.75, 9);
    expect(factor(-0.24)).toBeCloseTo(1.25, 9);
  });

  test("seeks only when far off, or when exactness is asked for", () => {
    expect(follow(0.26, false)).toEqual({ seek: true });
    expect(follow(-0.26, false)).toEqual({ seek: true });
    expect(follow(0.04, true)).toEqual({ seek: true });
    expect(follow(0.02, true)).toEqual({ seek: false, factor: 0.95 });
  });

  // The largest gap seen after a jump in the spike was 0.171 s.
  test.each([0.171, -0.171, 0.25, -0.25])("closes %f s to within 50 ms in a second", (start) => {
    let error = start;
    const dt = 1 / 60;
    let worstAfterOneSecond = 0;
    for (let t = 0; t < 3; t += dt) {
      const c = follow(error, false);
      if (c.seek) throw new Error("seek");
      error += (c.factor - 1) * dt;
      if (t >= 1) worstAfterOneSecond = Math.max(worstAfterOneSecond, Math.abs(error));
    }
    expect(worstAfterOneSecond).toBeLessThan(0.05);
    expect(Math.abs(error)).toBeLessThan(0.02);
  });
});

test("the listened-to camera is moved only when far off", () => {
  expect(leaderMustSeek(0.9, false)).toBe(false);
  expect(leaderMustSeek(-1.1, false)).toBe(true);
  expect(leaderMustSeek(0.04, true)).toBe(true);
  expect(leaderMustSeek(0.02, true)).toBe(false);
});

test("spread is the gap between the furthest ahead and furthest behind", () => {
  expect(spread([0.01, -0.03, 0.02])).toBeCloseTo(0.05, 9);
  expect(spread([0.4])).toBe(0);
  expect(spread([])).toBe(0);
});
