// Keeping the cameras together during playback. The camera being listened to
// sets the pace, because changing its speed would be heard. Every other
// camera is muted, so it can be played slightly faster or slower until it is
// back in step, which shows no jump the way a seek does.

/** Beyond this error, in seconds, a camera is moved by seeking. */
export const SEEK_BEYOND_S = 0.25;
/** After a jump or while paused, every camera is put within this. */
export const SETTLED_S = 0.03;
/** The listened-to camera is only ever moved by seeking, and rarely. */
export const LEADER_SEEK_BEYOND_S = 1.0;
/** Within this error a camera plays at its normal speed. */
const DEADBAND_S = 0.008;
/** Share of the error made up per second. */
const GAIN_PER_S = 2.5;
/** Most a camera is sped up or slowed down. */
const MAX_CHANGE = 0.25;
/** Speed changes are made in steps of this, so the player is not reset every frame. */
const STEP = 0.01;

export type Correction = { seek: true } | { seek: false; factor: number };

/**
 * What to do with a muted camera whose picture is `errorS` seconds ahead of
 * where it should be (behind, if negative). `exact` is for jumps and pauses.
 * The factor multiplies the camera's normal playback speed.
 */
export function follow(errorS: number, exact: boolean): Correction {
  const size = Math.abs(errorS);
  if (size > (exact ? SETTLED_S : SEEK_BEYOND_S)) return { seek: true };
  if (size <= DEADBAND_S) return { seek: false, factor: 1 };
  const change = Math.min(MAX_CHANGE, Math.max(STEP, size * GAIN_PER_S));
  const stepped = Math.round(change / STEP) * STEP;
  return { seek: false, factor: errorS > 0 ? 1 - stepped : 1 + stepped };
}

/** Whether the listened-to camera has to be moved. */
export function leaderMustSeek(errorS: number, exact: boolean): boolean {
  return Math.abs(errorS) > (exact ? SETTLED_S : LEADER_SEEK_BEYOND_S);
}

/** How far apart the given errors are: the cameras' spread, in seconds. */
export function spread(errors: number[]): number {
  return errors.length < 2 ? 0 : Math.max(...errors) - Math.min(...errors);
}
