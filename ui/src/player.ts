// Plays the cameras of a case against one clock. It works on the video
// elements directly, outside React, because it runs every frame.

import { AT_REST, follow, type Follower, leaderMustSeek, learnLoss, spread } from "./follow";
import { type Camera, clamp, inRange, localAt, timelineAt, totalLength } from "./timeline";

/** The clock never jumps by more than this per frame, for a tab that was asleep. */
const MAX_FRAME_S = 0.5;
/** After a jump, playback waits at most this long for every camera to be ready. */
const GATHER_WAIT_MS = 4000;
/**
 * The listened-to camera stutters for a moment each time it starts, so it
 * starts alone. The others wait this many seconds further on and join as it
 * reaches them, by when it is running evenly.
 */
const LEAD_S = 0.4;
/** A muted camera takes about this long to get going once told to play. */
const START_LATENCY_S = 0.03;
/** A camera's measured error is smoothed over about this many frames. */
const SMOOTHING = 0.2;
/** A smoothed error is acted on once it rests on this many frames. */
const MIN_FRAMES = 8;
/** A camera that has just started is left alone this long, in seconds. */
const START_REST_S = 0.3;

export interface CameraState {
  /** Whether the camera was recording at the current time. */
  inRange: boolean;
  /** Seconds the picture is ahead of where it should be; null when not showing. */
  error: number | null;
}

export class Player {
  /** Current timeline time in seconds. */
  T = 0;
  playing = false;
  speed = 1;
  /** The camera that is heard, which also sets the pace. */
  listenId: string | null;
  readonly cams: Camera[];
  readonly total: number;
  /** Cameras that are held as stills while playing, to spare a slow machine. */
  stills = new Set<string>();

  private videos = new Map<string, HTMLVideoElement>();
  private listeners = new Set<() => void>();
  private frame = 0;
  private last = 0;
  private followers = new Map<string, Follower>();
  /** Each camera's error, smoothed: the web view reports positions in steps. */
  private smoothed = new Map<string, { value: number; frames: number }>();
  /** Cameras whose last correction has not been judged yet. */
  private unjudged = new Set<string>();
  /** Time a correction is expected to lose to its changes of speed, as learned. */
  private loss = 0;
  /** Set while playback waits for the cameras to reach their places. */
  private gatheringSince: number | null = null;
  /** Timeline time at which the waiting cameras join in; null when they have. */
  private joinAt: number | null = null;

  constructor(cams: Camera[], listenId: string | null) {
    this.cams = cams;
    this.total = totalLength(cams);
    this.listenId = listenId;
  }

  /** Starts the clock; the returned function stops it. */
  start(): () => void {
    this.last = performance.now();
    const tick = (now: number) => {
      this.tick(now);
      this.frame = requestAnimationFrame(tick);
    };
    this.frame = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(this.frame);
      for (const v of this.videos.values()) v.pause();
    };
  }

  attach(id: string, video: HTMLVideoElement | null): void {
    if (video) {
      this.videos.set(id, video);
      if (this.playing) this.gather();
      else this.settle();
    } else {
      this.videos.delete(id);
    }
  }

  /** Calls `listener` after every frame; the returned function stops that. */
  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  setPlaying(on: boolean): void {
    this.playing = on && this.T < this.total;
    if (this.playing) this.gather();
    else this.settle();
    this.notify();
  }

  seek(T: number): void {
    this.T = clamp(T, 0, this.total);
    if (this.playing) this.gather();
    else this.settle();
    this.notify();
  }

  /**
   * Stops every camera at its exact place. Playback goes on once all of them
   * are ready there, so that they set off together: left to themselves they
   * take different times over a jump and come out of it apart.
   */
  private gather(): void {
    this.gatheringSince = performance.now();
    const leader = this.cams.find((c) => c.id === this.listenId);
    const video = leader && this.videos.get(leader.id);
    const led = !!leader && !!video && !video.error && inRange(leader, this.T);
    this.joinAt = led ? this.T + LEAD_S : null;
    this.settle(led ? LEAD_S : 0);
  }

  /**
   * Pauses every camera at its exact place, or, for the cameras that are not
   * listened to, `ahead` seconds further on.
   */
  private settle(ahead = 0): void {
    this.followers.clear();
    this.smoothed.clear();
    this.unjudged.clear();
    if (!this.playing) this.joinAt = null;
    for (const cam of this.cams) {
      const video = this.videos.get(cam.id);
      if (!video) continue;
      video.muted = cam.id !== this.listenId;
      if (!video.paused) video.pause();
      if (!inRange(cam, this.T) || video.error) continue;
      const waits = cam.id !== this.listenId && inRange(cam, this.T + ahead);
      const local = localAt(cam, waits ? this.T + ahead : this.T);
      if (Math.abs(video.currentTime - local) > 0.001) video.currentTime = local;
      const normal = this.speed * cam.rate;
      if (Math.abs(video.playbackRate - normal) > 1e-6) video.playbackRate = normal;
    }
  }

  /** Whether every camera that should be showing is ready to play from its place. */
  private gathered(): boolean {
    for (const cam of this.cams) {
      const video = this.videos.get(cam.id);
      if (!video || video.error || !inRange(cam, this.T)) continue;
      if (this.stills.has(cam.id) && cam.id !== this.listenId) continue;
      if (video.seeking || video.readyState < 3) return false;
    }
    return true;
  }

  setSpeed(speed: number): void {
    this.speed = speed;
    if (!this.playing) this.settle();
  }

  setListen(id: string): void {
    this.listenId = id;
    for (const [camId, video] of this.videos) video.muted = camId !== id;
    this.notify();
  }

  setStills(ids: Iterable<string>): void {
    this.stills = new Set(ids);
    if (this.playing) this.gather();
    else this.settle();
  }

  /** Tries out another start for a camera, as when it is placed by hand. */
  setOffset(id: string, offset: number): void {
    const cam = this.cams.find((c) => c.id === id);
    if (!cam) return;
    cam.offset = offset;
    if (this.playing) this.gather();
    else this.settle();
    this.notify();
  }

  /** Whether the cameras are playing and past the start of playback or a jump. */
  get steady(): boolean {
    return this.playing && this.gatheringSince === null && this.joinAt === null;
  }

  /** Whether playback is waiting for the cameras to reach their places. */
  get gathering(): boolean {
    return this.gatheringSince !== null;
  }

  state(id: string): CameraState {
    const cam = this.cams.find((c) => c.id === id);
    const video = this.videos.get(id);
    if (!cam || !inRange(cam, this.T)) return { inRange: false, error: null };
    if (!video || video.error || video.seeking) return { inRange: true, error: null };
    return { inRange: true, error: video.currentTime - localAt(cam, this.T) };
  }

  /** How far apart the cameras that are playing are, in seconds. */
  spread(): number {
    const errors = this.cams
      .filter((c) => !this.stills.has(c.id))
      .map((c) => this.state(c.id).error)
      .filter((e): e is number => e !== null);
    return spread(errors);
  }

  private tick(now: number): void {
    const dt = Math.min(MAX_FRAME_S, (now - this.last) / 1000);
    this.last = now;
    if (this.playing && this.gatheringSince !== null) {
      if (this.gathered() || now - this.gatheringSince > GATHER_WAIT_MS) {
        this.gatheringSince = null;
        this.apply(now);
      }
    } else if (this.playing) {
      this.advance(dt);
      if (this.joinAt !== null && this.T >= this.joinAt - START_LATENCY_S * this.speed) {
        this.joinAt = null;
      }
      if (this.T >= this.total) {
        this.T = this.total;
        this.setPlaying(false);
      } else {
        this.apply(now);
      }
    }
    this.notify();
  }

  /** Moves the clock: by the listened-to camera when it is showing, else by time. */
  private advance(dt: number): void {
    const leader = this.cams.find((c) => c.id === this.listenId);
    const video = leader && this.videos.get(leader.id);
    if (leader && video && !video.error && inRange(leader, this.T)) {
      // While it seeks or waits for data the clock waits with it.
      if (!video.paused && !video.seeking && video.readyState >= 2) {
        this.T = Math.max(this.T, timelineAt(leader, video.currentTime));
      }
      return;
    }
    this.T += dt * this.speed;
  }

  /** Keeps every video on the clock while playing. `now` is in milliseconds. */
  private apply(now: number): void {
    for (const cam of this.cams) {
      const video = this.videos.get(cam.id);
      if (!video) continue;
      const leads = cam.id === this.listenId;
      video.muted = !leads;
      if (!inRange(cam, this.T) || video.error) {
        if (!video.paused) video.pause();
        this.followers.delete(cam.id);
        this.smoothed.delete(cam.id);
        continue;
      }
      // A still is left where it is until the next pause or jump.
      if (this.stills.has(cam.id) && !leads) continue;
      // So is a camera waiting for the listened-to one to reach it.
      if (this.joinAt !== null && !leads) continue;

      const local = localAt(cam, this.T);
      const error = video.currentTime - local;
      const normal = this.speed * cam.rate;
      let rate = normal;
      if (leads) {
        this.followers.delete(cam.id);
        if (!video.seeking && leaderMustSeek(error, false)) video.currentTime = local;
      } else if (video.paused) {
        // Just starting: it is judged once it has had time to get going.
        this.followers.set(cam.id, { ...AT_REST, restUntil: now / 1000 + START_REST_S });
      } else if (!video.seeking) {
        rate = normal * this.correct(cam.id, error, now / 1000, () => {
          video.currentTime = local;
        });
      }
      if (Math.abs(video.playbackRate - rate) > 1e-6) video.playbackRate = rate;
      if (video.paused) video.play().catch(() => {});
    }
  }

  /**
   * Decides what to do about a muted camera that is `error` seconds ahead,
   * calling `seek` if it must be moved. Returns the factor for its speed.
   */
  private correct(id: string, error: number, now: number, seek: () => void): number {
    const was = this.followers.get(id) ?? AT_REST;
    // Seeking goes by the error as measured.
    const measured = follow(was, error, now, false, this.speed);
    if (measured.seek) {
      seek();
      this.smoothed.delete(id);
      this.unjudged.delete(id);
      this.followers.set(id, measured.next);
      return 1;
    }
    // A correction goes by the smoothed error, taken while the camera plays
    // at normal speed and is not resting.
    if (was.factor === 1 && now < was.restUntil) {
      this.smoothed.delete(id);
      return 1;
    }
    const before = this.smoothed.get(id) ?? { value: error, frames: 0 };
    const smooth = {
      value: before.value + SMOOTHING * (error - before.value),
      frames: before.frames + 1,
    };
    this.smoothed.set(id, smooth);
    if (was.factor === 1 && smooth.frames < MIN_FRAMES) return 1;
    // Where the last correction left the camera says what its changes of speed cost.
    if (was.factor === 1 && this.unjudged.delete(id)) {
      this.loss = learnLoss(this.loss, smooth.value);
    }
    const next = follow(was, smooth.value, now, false, this.speed, this.loss).next;
    if (next.factor === 1 && was.factor !== 1) {
      this.smoothed.delete(id);
      this.unjudged.add(id);
    }
    this.followers.set(id, next);
    return next.factor;
  }

  private notify(): void {
    for (const listener of this.listeners) listener();
  }
}
