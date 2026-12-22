// Finding out whether this computer's web view can really show a video. Some
// files load and play their clock with no picture at all, so the test is a
// decoded frame, not the absence of an error.

/** How long a video gets to load, and then to show a frame. */
const LOAD_WAIT_MS = 10000;
const FRAME_WAIT_MS = 5000;

function once(target: EventTarget, names: string[], waitMs: number): Promise<string> {
  return new Promise((resolve) => {
    const done = (name: string) => {
      clearTimeout(timer);
      for (const n of names) target.removeEventListener(n, listeners[n]);
      resolve(name);
    };
    const listeners: Record<string, () => void> = {};
    for (const n of names) {
      listeners[n] = () => done(n);
      target.addEventListener(n, listeners[n]);
    }
    const timer = setTimeout(() => done("timeout"), waitMs);
  });
}

export interface PictureResult {
  /** Null when it could not be told, because the window was not in view. */
  ok: boolean | null;
  /** What was seen, for a report: sizes, the error if any. */
  detail: string;
}

/** Loads the video at `url` out of sight and reports whether a picture came. */
export async function showsPicture(url: string): Promise<PictureResult> {
  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.preload = "auto";
  // In the page but out of sight: a detached video may never decode.
  video.style.cssText = "position:fixed;left:0;top:0;width:2px;height:2px;opacity:0;pointer-events:none";
  document.body.appendChild(video);
  try {
    video.src = url;
    const loaded = await once(video, ["loadeddata", "error"], LOAD_WAIT_MS);
    if (loaded !== "loadeddata") {
      return { ok: false, detail: `${loaded}${video.error ? ` ${video.error.code} ${video.error.message}` : ""}` };
    }
    const size = `${video.videoWidth}x${video.videoHeight}`;
    if (video.videoWidth === 0 || video.videoHeight === 0) return { ok: false, detail: `picture size ${size}` };
    if (!("requestVideoFrameCallback" in video)) return { ok: true, detail: size };

    const frame = new Promise<boolean>((resolve) => {
      const timer = setTimeout(() => resolve(false), FRAME_WAIT_MS);
      video.requestVideoFrameCallback(() => {
        clearTimeout(timer);
        resolve(true);
      });
    });
    video.play().catch(() => {});
    // A web view shows no frames while its window is covered or minimised, so
    // a wait that was not in view throughout proves nothing.
    let hidden = document.hidden;
    const watch = () => {
      hidden ||= document.hidden;
    };
    document.addEventListener("visibilitychange", watch);
    const shown = await frame;
    document.removeEventListener("visibilitychange", watch);
    if (shown) return { ok: true, detail: size };
    const decoded = video.getVideoPlaybackQuality?.().totalVideoFrames ?? 0;
    if (decoded > 0) return { ok: true, detail: `${size}, ${decoded} frames decoded` };
    if (hidden || !document.hasFocus()) return { ok: null, detail: `${size}, window not in view` };
    return { ok: false, detail: `${size}, no frame shown` };
  } finally {
    video.pause();
    video.removeAttribute("src");
    video.load();
    video.remove();
  }
}

const KEY = "picture:";

/** What an earlier check on this computer found for the file with this fingerprint. */
export function knownPicture(sha256: string): boolean | null {
  const value = localStorage.getItem(KEY + sha256);
  return value === null ? null : value === "ok";
}

export function rememberPicture(sha256: string, ok: boolean): void {
  localStorage.setItem(KEY + sha256, ok ? "ok" : "no");
}
