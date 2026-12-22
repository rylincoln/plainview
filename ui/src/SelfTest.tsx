import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState } from "react";
import { errorText, fileUrl } from "./api";
import { Player } from "./player";
import { type Measured, reportText, type Sample, summarise } from "./measure";
import { text } from "./text";
import type { Camera } from "./timeline";

interface Clip {
  id: string;
  path: string;
  width: number;
  height: number;
  offset_s: number;
  duration_s: number;
}

interface ClipSet {
  encoder: string;
  clips: Clip[];
}

/** The test starts here on its timeline, where every camera is recording. */
const START_T = 8;
/** Seconds of playing before the jump, and again after it. */
const HALF_S = 14;
/** How far the jump goes. */
const JUMP_S = 10;
/** How long the videos get to load before the test goes ahead without them. */
const LOAD_WAIT_MS = 15000;

type Phase = "preparing" | "loading" | "playing" | "done";

export function SelfTest({ onClose }: { onClose: (() => void) | null }) {
  const [set, setSet] = useState<ClipSet | null>(null);
  const [phase, setPhase] = useState<Phase>("preparing");
  const [report, setReport] = useState("");
  const [failure, setFailure] = useState<string | null>(null);
  const videos = useRef(new Map<string, HTMLVideoElement>());

  useEffect(() => {
    invoke<ClipSet>("self_test_set").then(
      (made) => {
        setSet(made);
        setPhase("loading");
      },
      (e) => setFailure(errorText(e)),
    );
  }, []);

  const cams: Camera[] = useMemo(
    () =>
      (set?.clips ?? []).map((c, i) => ({
        id: c.id,
        label: text.selfTest.camera(i + 1, c.width, c.height),
        offset: c.offset_s,
        rate: 1,
        duration: c.duration_s,
      })),
    [set],
  );

  useEffect(() => {
    if (!set || phase !== "loading") return;
    let cancelled = false;
    const player = new Player(cams, cams[0]?.id ?? null);
    const stop = player.start();
    const frames = new Map<string, number>();

    const run = async () => {
      for (const cam of cams) player.attach(cam.id, videos.current.get(cam.id) ?? null);
      player.seek(START_T);
      const loaded = () => [...videos.current.values()].every((v) => v.readyState >= 2 || v.error);
      const deadline = performance.now() + LOAD_WAIT_MS;
      while (!loaded() && performance.now() < deadline && !cancelled) await sleep(100);
      if (cancelled) return;

      for (const [id, video] of videos.current) {
        frames.set(id, 0);
        const count = () => {
          frames.set(id, (frames.get(id) ?? 0) + 1);
          if (!cancelled) video.requestVideoFrameCallback(count);
        };
        if ("requestVideoFrameCallback" in video) video.requestVideoFrameCallback(count);
      }

      setPhase("playing");
      const samples: Sample[] = [];
      // A frame-by-frame trace for whoever is tuning playback; off unless built with it.
      const tracing = !!import.meta.env.VITE_SELF_TEST_TRACE;
      const debug: string[] = [];
      const began = performance.now();
      let jumped = false;
      player.setPlaying(true);
      const unsubscribe = player.subscribe(() => {
        const t = (performance.now() - began) / 1000;
        if (!jumped && t >= HALF_S) {
          jumped = true;
          player.seek(player.T + JUMP_S);
        }
        const showing = !player.gathering && cams.every((c) => player.state(c.id).error !== null);
        samples.push({ t, spread: showing ? player.spread() : null });
        if (!tracing) return;
        debug.push(
          [t.toFixed(3), player.T.toFixed(3)]
            .concat(
              cams.map((c) => {
                const v = videos.current.get(c.id);
                return `${v?.currentTime.toFixed(3)}/${v?.playbackRate.toFixed(2)}/${v?.seeking ? "s" : ""}${v?.readyState}`;
              }),
            )
            .join(" "),
        );
      });
      await sleep(HALF_S * 2 * 1000);
      unsubscribe();
      const played = (performance.now() - began) / 1000;
      player.setPlaying(false);
      if (cancelled) return;

      const measured: Measured = {
        samples,
        jumpAt: HALF_S,
        cameras: cams.map((cam) => {
          const video = videos.current.get(cam.id);
          const counted = frames.get(cam.id) ?? 0;
          const total = counted || (video?.getVideoPlaybackQuality?.().totalVideoFrames ?? 0);
          return {
            label: cam.label,
            picture: !!video && !video.error && video.videoWidth > 0,
            fps: total / played,
          };
        }),
      };
      const summary = summarise(measured);
      const version = await invoke<string>("app_version").catch(() => "?");
      const made = reportText(measured, summary, {
        "App version": version,
        "Test clips": set.encoder,
        System: navigator.userAgent,
        Processors: String(navigator.hardwareConcurrency ?? "?"),
        Screen: `${screen.width}x${screen.height} at ${window.devicePixelRatio}x`,
      });
      const trace = tracing ? `\n\n${debug.join("\n")}` : "";
      setReport(made);
      setPhase("done");
      await invoke("self_test_done", { report: made + trace, passed: summary.passed });
    };
    run().catch((e) => setFailure(errorText(e)));
    return () => {
      cancelled = true;
      stop();
    };
  }, [set, cams, phase === "preparing"]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    // An app started only for the test still has to report a test that could not run.
    if (failure) void invoke("self_test_done", { report: `Playback self-test could not run: ${failure}`, passed: false });
  }, [failure]);

  return (
    <>
      <header className="bar">
        {onClose && <button onClick={onClose}>‹ {text.viewer.back}</button>}
        <strong>{text.selfTest.title}</strong>
        <span className="muted">{failure ? "" : text.selfTest.phase[phase]}</span>
      </header>
      {failure && <div className="error-bar">{failure}</div>}
      {phase === "done" ? (
        <div className="page">
          <p className="muted">{text.selfTest.done}</p>
          <textarea className="report" readOnly value={report} />
          <div className="row">
            <button className="primary" onClick={() => void navigator.clipboard.writeText(report)}>
              {text.selfTest.copy}
            </button>
          </div>
        </div>
      ) : (
        <div className="viewer" style={{ gridTemplateColumns: "1fr" }}>
          <div className="left">
            <p className="muted" style={{ padding: "0 12px" }}>
              {text.selfTest.intro}
            </p>
            <div className="grid">
              {(set?.clips ?? []).map((clip) => (
                <div className="pane" key={clip.id}>
                  <video
                    ref={(el) => {
                      if (el) videos.current.set(clip.id, el);
                      else videos.current.delete(clip.id);
                    }}
                    src={fileUrl(clip.path)}
                    preload="auto"
                    muted
                    playsInline
                  />
                </div>
              ))}
            </div>
          </div>
        </div>
      )}
    </>
  );
}

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
