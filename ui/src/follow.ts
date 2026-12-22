// Keeping the cameras together during playback. The camera being listened to
// sets the pace, because changing its speed would be heard. Every other
// camera is muted, so it can be played slightly faster or slower until it is
// back in step, which shows no jump the way a seek does.
//
// A web view stutters when a video's speed is changed, so speed is changed as
// seldom as possible: one correction, sized to close the gap, held until it
// should have, then normal speed and a short rest before looking again.
//
// Some web views also lose a few hundredths of a second at each change of
// speed. How much is learned from where the camera ends up after each
// correction, and the next correction allows for it.

/** Beyond this error, in seconds, a camera is moved by seeking. */
export const SEEK_BEYOND_S = 0.4;
/** After a jump or while paused, every camera is put within this. */
export const SETTLED_S = 0.03;
/** The listened-to camera is only ever moved by seeking, and rarely. */
export const LEADER_SEEK_BEYOND_S = 1.0;
/** A camera is corrected once it is further off than this. */
export const START_S = 0.025;
/** A correction aims to close the gap in about this long. */
const AIM_S = 0.5;
/** Least and most a camera is sped up or slowed down. */
const MIN_CHANGE = 0.05;
const MAX_CHANGE = 0.25;
/** After a correction or a seek, the camera is left alone this long. */
const REST_S = 0.3;

/** A correction lasts at least this long. */
const MIN_CORRECTION_S = 0.05;
/** The most a correction is taken to lose to the changes of speed themselves. */
const MAX_LOSS_S = 0.15;
/** Share of a newly seen loss that is believed. */
const LEARNING = 0.5;

/** What is being done about one muted camera. Times are in seconds. */
export interface Follower {
  /** Multiplies the camera's normal playback speed; 1 when not correcting. */
  factor: number;
  /** When the correction under way ends. */
  until: number;
  /** Until when the camera is left alone. */
  restUntil: number;
}

export const AT_REST: Follower = { factor: 1, until: 0, restUntil: 0 };

export interface Step {
  /** Whether the camera has to be moved by seeking. */
  seek: boolean;
  next: Follower;
}

/**
 * Decides what to do with a muted camera whose picture is `errorS` seconds
 * ahead of where it should be (behind, if negative) at time `now`. `exact` is
 * for jumps and pauses. `speed` is the playback speed the viewer is set to,
 * and `lossS` the time a correction is expected to lose to its two changes
 * of speed.
 */
export function follow(
  f: Follower,
  errorS: number,
  now: number,
  exact: boolean,
  speed = 1,
  lossS = 0,
): Step {
  const size = Math.abs(errorS);
  if (size > (exact ? SETTLED_S : SEEK_BEYOND_S)) {
    return { seek: true, next: { factor: 1, until: 0, restUntil: now + REST_S } };
  }
  if (f.factor !== 1) {
    if (now < f.until) return { seek: false, next: f };
    return { seek: false, next: { factor: 1, until: 0, restUntil: now + REST_S } };
  }
  if (now < f.restUntil || size <= START_S) return { seek: false, next: f };
  // Time the camera has to make up, counting what the correction will lose.
  const gain = lossS - errorS;
  const change = Math.min(MAX_CHANGE, Math.max(MIN_CHANGE, Math.abs(gain) / AIM_S));
  return {
    seek: false,
    next: {
      factor: gain < 0 ? 1 - change : 1 + change,
      until: now + Math.max(MIN_CORRECTION_S, Math.abs(gain) / (change * speed)),
      restUntil: 0,
    },
  };
}

/**
 * The expected loss of a correction, revised by where the last one left the
 * camera: `residualS` seconds ahead of its place (behind, if negative), when
 * it was meant to end exactly there.
 */
export function learnLoss(lossS: number, residualS: number): number {
  return Math.min(MAX_LOSS_S, Math.max(0, lossS - LEARNING * residualS));
}

/** Whether the listened-to camera has to be moved. */
export function leaderMustSeek(errorS: number, exact: boolean): boolean {
  return Math.abs(errorS) > (exact ? SETTLED_S : LEADER_SEEK_BEYOND_S);
}

/** How far apart the given errors are: the cameras' spread, in seconds. */
export function spread(errors: number[]): number {
  return errors.length < 2 ? 0 : Math.max(...errors) - Math.min(...errors);
}
