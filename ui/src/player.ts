// Plays the cameras of a case against one clock. It works on the video
// elements directly, outside React, because it runs every frame.

import { follow, leaderMustSeek, spread } from "./follow";
import { type Camera, clamp, inRange, localAt, timelineAt, totalLength } from "./timeline";

/** The clock never jumps by more than this per frame, for a tab that was asleep. */
const MAX_FRAME_S = 0.5;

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
      this.apply(true);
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
    this.apply(!this.playing);
    this.notify();
  }

  seek(T: number): void {
    this.T = clamp(T, 0, this.total);
    this.apply(true);
    this.notify();
  }

  setSpeed(speed: number): void {
    this.speed = speed;
    this.apply(false);
  }

  setListen(id: string): void {
    this.listenId = id;
    this.apply(false);
    this.notify();
  }

  setStills(ids: Iterable<string>): void {
    this.stills = new Set(ids);
    this.apply(true);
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
    if (this.playing) {
      this.advance(dt);
      if (this.T >= this.total) {
        this.T = this.total;
        this.setPlaying(false);
      } else {
        this.apply(false);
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

  /** Brings every video to the clock. `exact` is for jumps and pauses. */
  private apply(exact: boolean): void {
    for (const cam of this.cams) {
      const video = this.videos.get(cam.id);
      if (!video) continue;
      const leads = cam.id === this.listenId;
      video.muted = !leads;
      if (!inRange(cam, this.T) || video.error) {
        if (!video.paused) video.pause();
        continue;
      }
      const local = localAt(cam, this.T);
      const error = video.currentTime - local;
      const normal = this.speed * cam.rate;
      const still = this.stills.has(cam.id) && !leads;
      const moving = this.playing && !still;

      let rate = normal;
      if (still && this.playing) {
        // Left where it is until the next pause or jump.
      } else if (leads) {
        if (!video.seeking && leaderMustSeek(error, exact)) video.currentTime = local;
      } else {
        const correction = follow(error, exact || !this.playing);
        if (correction.seek) {
          if (!video.seeking) video.currentTime = local;
        } else if (moving) {
          rate = normal * correction.factor;
        }
      }
      if (Math.abs(video.playbackRate - rate) > 1e-6) video.playbackRate = rate;

      if (moving && video.paused) video.play().catch(() => {});
      if (!moving && !video.paused) video.pause();
    }
  }

  private notify(): void {
    for (const listener of this.listeners) listener();
  }
}
