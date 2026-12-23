// What is concluded from how far apart the cameras were: the self-test's
// verdict, and whether ordinary playback is having trouble.

/** One look at the cameras while the test plays. */
export interface Sample {
  /** Seconds since playback began. */
  t: number;
  /** Gap between the cameras furthest ahead and behind, in seconds; null
   *  while any camera is still moving to its place. */
  spread: number | null;
}

export interface CameraResult {
  label: string;
  /** Whether the web view produced a picture at all. */
  picture: boolean;
  /** Frames shown per second of playing. */
  fps: number;
}

export interface Measured {
  samples: Sample[];
  /** When the jump was made, in seconds since playback began. */
  jumpAt: number;
  cameras: CameraResult[];
}

export interface Summary {
  steadyMedianMs: number;
  steady95Ms: number;
  steadyMaxMs: number;
  /** Seconds after the jump until the cameras were back together; null if
   *  they never were. */
  settleS: number | null;
  passed: boolean;
}

/** Cameras are together when no further apart than this. */
export const TARGET_SPREAD_S = 0.05;
/** After a jump they must be together again within this. */
export const TARGET_SETTLE_S = 1.0;
/** The test clips run at 30 frames a second; fewer than this is not smooth. */
export const MIN_FPS = 20;
/** Playback is given this long to get going before it is judged. */
const START_UP_S = 2;
/** After the jump, samples count as steady again from here. */
const JUMP_ALLOWANCE_S = 2;

function percentile(sorted: number[], p: number): number {
  if (!sorted.length) return Number.NaN;
  return sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))];
}

export function summarise(m: Measured): Summary {
  const steady = m.samples
    .filter((s) => s.t >= START_UP_S && (s.t < m.jumpAt || s.t >= m.jumpAt + JUMP_ALLOWANCE_S))
    .map((s) => (s.spread === null ? Number.POSITIVE_INFINITY : s.spread))
    .sort((a, b) => a - b);
  const after = m.samples.filter((s) => s.t >= m.jumpAt);
  const apart = (s: Sample) => s.spread === null || s.spread > TARGET_SPREAD_S;
  const lastApart = after.findLast(apart);
  const together = after.find((s) => !apart(s) && (!lastApart || s.t > lastApart.t));
  const settleS = together ? (lastApart ? together.t - m.jumpAt : 0) : null;

  const steady95Ms = percentile(steady, 0.95) * 1000;
  const passed =
    steady.length > 0 &&
    steady95Ms <= TARGET_SPREAD_S * 1000 &&
    settleS !== null &&
    settleS <= TARGET_SETTLE_S &&
    m.cameras.every((c) => c.picture && c.fps >= MIN_FPS);
  return {
    steadyMedianMs: percentile(steady, 0.5) * 1000,
    steady95Ms,
    steadyMaxMs: (steady.at(-1) ?? Number.NaN) * 1000,
    settleS,
    passed,
  };
}

const ms = (value: number) => (Number.isFinite(value) ? `${value.toFixed(0)} ms` : "not measured");

/** The report as plain text, to paste into an issue. */
export function reportText(m: Measured, s: Summary, system: Record<string, string>): string {
  const lines = [
    `Playback self-test: ${s.passed ? "PASSED" : "DID NOT PASS"}`,
    "",
    `Cameras apart, steady playback: median ${ms(s.steadyMedianMs)}, 95% of the time within ${ms(s.steady95Ms)}, worst ${ms(s.steadyMaxMs)} (target ${TARGET_SPREAD_S * 1000} ms)`,
    `Back together after a jump: ${s.settleS === null ? "never" : `${s.settleS.toFixed(2)} s`} (target ${TARGET_SETTLE_S.toFixed(1)} s)`,
    "",
    ...m.cameras.map(
      (c) => `${c.label}: ${c.picture ? `${c.fps.toFixed(1)} frames a second` : "NO PICTURE"}`,
    ),
    "",
    ...Object.entries(system).map(([key, value]) => `${key}: ${value}`),
  ];
  return lines.join("\n");
}

/** Cameras this far apart, in seconds, count as out of step while watching. */
const OUT_OF_STEP_S = 0.1;
/** Playback is judged over this many frames at a time. */
const JUDGED_FRAMES = 600;
/** Out of step for more than this share of them is trouble. */
const TROUBLE_SHARE = 0.3;
/** Frames after a start or a jump that are not held against playback. */
const SETTLING_FRAMES = 60;

/**
 * Judges ordinary playback. The result is given one reading per frame: how
 * far apart the cameras are, or null when there is nothing to judge. It
 * answers true when a stretch of playing has just ended with the cameras
 * out of step for too much of it.
 */
export function troubleWatch(): (apart: number | null) => boolean {
  let frames = 0;
  let out = 0;
  let settling = SETTLING_FRAMES;
  return (apart) => {
    if (apart === null) {
      settling = SETTLING_FRAMES;
      return false;
    }
    if (settling > 0) {
      settling--;
      return false;
    }
    frames++;
    if (apart > OUT_OF_STEP_S) out++;
    if (frames < JUDGED_FRAMES) return false;
    const trouble = out / frames > TROUBLE_SHARE;
    frames = 0;
    out = 0;
    return trouble;
  };
}
