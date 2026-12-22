// Where each camera sits on the shared timeline. Everything follows one rule:
// local = (T - offset) * rate, with T = 0 at the start of the earliest camera.

export interface Camera {
  id: string;
  label: string;
  /** Timeline time at which the recording starts, in seconds. */
  offset: number;
  /** Seconds of the camera's own time per second of timeline. */
  rate: number;
  /** Length of the recording in its own time, in seconds. */
  duration: number;
}

/** A recording counts as over this long before its end, where players stall. */
const END_MARGIN_S = 0.05;

export function localAt(c: Camera, T: number): number {
  return (T - c.offset) * c.rate;
}

export function timelineAt(c: Camera, local: number): number {
  return local / c.rate + c.offset;
}

/** Whether the camera was recording at timeline time T. */
export function inRange(c: Camera, T: number): boolean {
  const local = localAt(c, T);
  return local >= 0 && local < c.duration - END_MARGIN_S;
}

/** Timeline time at which the last camera stops. */
export function totalLength(cams: Camera[]): number {
  return Math.max(0, ...cams.map((c) => timelineAt(c, c.duration)));
}

export function clamp(x: number, lo: number, hi: number): number {
  return Math.min(Math.max(x, lo), hi);
}

const pad = (n: number) => (n < 10 ? "0" : "") + n;

/** Seconds as H:MM:SS, rounded down. */
export function hms(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds + 1e-6));
  return `${Math.floor(s / 3600)}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
}

/** Seconds with a sign and two decimals, for offsets: "+90.63 s". */
export function signedSeconds(seconds: number): string {
  const rounded = Math.round(seconds * 100) / 100;
  return `${rounded < 0 ? "−" : "+"}${Math.abs(rounded).toFixed(2)} s`;
}

/** A clock time read off one frame of one camera. */
export interface ClockReading {
  cameraId: string;
  /** Seconds into that camera's own recording. */
  local: number;
  /** What the frame showed, as YYYY-MM-DDTHH:MM:SS. */
  at: string;
}

/**
 * The clock time at timeline time T as "YYYY-MM-DD HH:MM:SS", going by a
 * reading, or null if the reading's camera is not among `cams` or its time
 * cannot be understood. No time zone is involved: the result is in whatever
 * zone the recorder's clock was set to.
 */
export function clockAt(reading: ClockReading, cams: Camera[], T: number): string | null {
  const cam = cams.find((c) => c.id === reading.cameraId);
  const m = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})$/.exec(reading.at);
  if (!cam || !m) return null;
  const [year, month, day, hour, minute, second] = m.slice(1).map(Number);
  // UTC is used only as a calendar without daylight saving.
  const read = Date.UTC(year, month - 1, day, hour, minute, second);
  const shown = new Date(read + Math.floor(T - timelineAt(cam, reading.local)) * 1000);
  if (Number.isNaN(shown.getTime())) return null;
  return shown.toISOString().slice(0, 19).replace("T", " ");
}

/**
 * The hand-set start to store for a camera that should begin at timeline time
 * `wanted`. Hand-set starts are kept in seconds after the first camera's
 * start, so that they hold when the timeline's zero moves.
 */
export function manualOffsetFor(first: Camera, wanted: number): number {
  return wanted - first.offset;
}

/**
 * The loudest level (0 to 9) under each of `width` columns of a strip that
 * spans `total` seconds, or -1 where the track has no audio. `loudness` holds
 * one digit per second of the track's own time.
 */
export function stripColumns(
  loudness: string,
  offset: number,
  rate: number,
  total: number,
  width: number,
): number[] {
  const columns: number[] = [];
  for (let x = 0; x < width; x++) {
    const from = Math.floor(((x / width) * total - offset) * rate);
    const to = Math.floor((((x + 1) / width) * total - offset) * rate);
    let max = -1;
    for (let s = Math.max(0, from); s <= to && s < loudness.length; s++) {
      max = Math.max(max, loudness.charCodeAt(s) - 48);
    }
    columns.push(max);
  }
  return columns;
}
