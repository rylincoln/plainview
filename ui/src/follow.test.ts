import { describe, expect, test } from "vitest";
import { AT_REST, follow, type Follower, leaderMustSeek, learnLoss, spread } from "./follow";

describe("follow", () => {
  test("leaves a camera alone when it is in step", () => {
    for (const error of [0, 0.025, -0.025]) {
      expect(follow(AT_REST, error, 10, false)).toEqual({ seek: false, next: AT_REST });
    }
  });

  test("slows a camera that is ahead, for as long as that takes", () => {
    const { seek, next } = follow(AT_REST, 0.05, 10, false);
    expect(seek).toBe(false);
    expect(next.factor).toBeCloseTo(0.9, 9);
    expect(next.until).toBeCloseTo(10.5, 9);
  });

  test("speeds up a camera that is behind, by no more than a quarter", () => {
    const { next } = follow(AT_REST, -0.3, 10, false);
    expect(next.factor).toBeCloseTo(1.25, 9);
    expect(next.until).toBeCloseTo(11.2, 9);
  });

  test("a faster viewer speed closes the gap sooner", () => {
    expect(follow(AT_REST, 0.05, 10, false, 2).next.until).toBeCloseTo(10.25, 9);
  });

  test("holds a correction whatever the error does, then rests", () => {
    const correcting: Follower = { factor: 0.9, until: 10.5, restUntil: 0 };
    expect(follow(correcting, -0.1, 10.2, false).next).toBe(correcting);
    const ended = follow(correcting, 0.04, 10.5, false).next;
    expect(ended).toEqual({ factor: 1, until: 0, restUntil: 10.8 });
    expect(follow(ended, 0.04, 10.7, false).next).toBe(ended);
    expect(follow(ended, 0.04, 10.8, false).next.factor).toBeLessThan(1);
  });

  test("seeks only when far off, or when exactness is asked for", () => {
    expect(follow(AT_REST, 0.41, 10, false).seek).toBe(true);
    expect(follow(AT_REST, -0.41, 10, false).seek).toBe(true);
    expect(follow(AT_REST, 0.04, 10, true).seek).toBe(true);
    expect(follow(AT_REST, 0.02, 10, true).seek).toBe(false);
    // A seek ends any correction and is followed by a rest.
    const correcting: Follower = { factor: 1.25, until: 11, restUntil: 0 };
    expect(follow(correcting, 0.5, 10, false).next).toEqual({ factor: 1, until: 0, restUntil: 10.3 });
  });

  // The largest gap seen after a jump in the spike was 0.171 s.
  test.each([0.171, -0.171, 0.25, -0.25, 0.04])("closes %f s to within 50 ms in a second", (start) => {
    let error = start;
    let f = AT_REST;
    let changes = 0;
    const dt = 1 / 60;
    let worstAfterOneSecond = 0;
    for (let t = 0; t < 3; t += dt) {
      const step = follow(f, error, t, false);
      expect(step.seek).toBe(false);
      if (step.next.factor !== f.factor) changes++;
      f = step.next;
      error += (f.factor - 1) * dt;
      if (t >= 1) worstAfterOneSecond = Math.max(worstAfterOneSecond, Math.abs(error));
    }
    expect(worstAfterOneSecond).toBeLessThan(0.03);
    // Speed is changed once to correct and once to go back to normal.
    expect(changes).toBe(2);
  });
});

describe("a web view that loses time at each change of speed", () => {
  test("the expected loss is allowed for", () => {
    // 50 ms behind and 60 ms to be lost: 110 ms to make up.
    const behind = follow(AT_REST, -0.05, 10, false, 1, 0.06).next;
    expect(behind.factor).toBeCloseTo(1.22, 9);
    expect(behind.until).toBeCloseTo(10.5, 9);
    // 40 ms ahead, but the changes alone would lose 60: it is sped up a little.
    const ahead = follow(AT_REST, 0.04, 10, false, 1, 0.06).next;
    expect(ahead.factor).toBeCloseTo(1.05, 9);
    expect(ahead.until).toBeCloseTo(10.4, 9);
    // The changes alone will do: the correction is as short as can be.
    const justRight = follow(AT_REST, 0.06, 10, false, 1, 0.06).next;
    expect(justRight.until).toBeCloseTo(10.05, 9);
  });

  test("the loss is learned from where corrections end, within limits", () => {
    expect(learnLoss(0, -0.06)).toBeCloseTo(0.03, 9);
    expect(learnLoss(0.03, -0.03)).toBeCloseTo(0.045, 9);
    expect(learnLoss(0.03, 0.02)).toBeCloseTo(0.02, 9);
    expect(learnLoss(0.01, 0.1)).toBe(0);
    expect(learnLoss(0.14, -0.5)).toBe(0.15);
  });

  test.each([0, 0.03, 0.06])("a camera losing %f s per correction is still brought in", (lost) => {
    // Each change of speed costs half the loss, as measured on WebKit.
    let error = -0.06;
    let f = AT_REST;
    let loss = 0;
    let wasCorrecting = false;
    let judged = true;
    const dt = 1 / 60;
    let worstLate = 0;
    for (let t = 0; t < 12; t += dt) {
      const idle = f.factor === 1 && t >= f.restUntil;
      if (idle && !judged) {
        loss = learnLoss(loss, error);
        judged = true;
      }
      const next = follow(f, error, t, false, 1, loss).next;
      if (next.factor !== f.factor) error -= lost / 2;
      f = next;
      if (f.factor !== 1) wasCorrecting = true;
      else if (wasCorrecting) {
        wasCorrecting = false;
        judged = false;
      }
      error += (f.factor - 1) * dt;
      if (t >= 6) worstLate = Math.max(worstLate, Math.abs(error));
    }
    expect(worstLate).toBeLessThanOrEqual(0.025);
    expect(loss).toBeCloseTo(lost, 1);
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
