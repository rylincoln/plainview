import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type CaseView, errorText, fileUrl } from "./api";
import { camerasOf, firstToHear, TRACK_COLORS, videoExtensions } from "./cameras";
import { Player } from "./player";
import { text } from "./text";
import { type Camera, clockAt, hms, localAt, signedSeconds, stripColumns } from "./timeline";
import { usePlayer } from "./usePlayer";

const SPEEDS = [0.5, 1, 1.5, 2, 3];

interface Props {
  view: CaseView;
  onView: (view: CaseView) => void;
  onError: (message: string) => void;
  onBack: () => void;
  onAddVideos: () => void;
  onRemove: (id: string) => void;
}

export function Viewer({ view, onView, onError, onBack, onAddVideos, onRemove }: Props) {
  const cams = useMemo(() => camerasOf(view), [view]);
  const camsKey = JSON.stringify(cams);
  const lastT = useRef(0);
  const player = useMemo(() => {
    const p = new Player(cams, firstToHear(view.case.sources, cams));
    p.seek(lastT.current);
    return p;
    // Rebuilt only when a camera's place changes, not on every new view.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [camsKey]);
  useEffect(() => {
    const stop = player.start();
    const unsubscribe = player.subscribe(() => {
      lastT.current = player.T;
    });
    return () => {
      unsubscribe();
      stop();
    };
  }, [player]);

  const playing = usePlayer(player, (p) => p.playing);
  const listenId = usePlayer(player, (p) => p.listenId);
  const second = usePlayer(player, (p) => Math.floor(p.T));
  const [speed, setSpeed] = useState(1);
  const [big, setBig] = useState<string | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName.toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;
      if (e.code === "Space") player.setPlaying(!player.playing);
      else if (e.code === "ArrowLeft") player.seek(player.T - (e.shiftKey ? 30 : 5));
      else if (e.code === "ArrowRight") player.seek(player.T + (e.shiftKey ? 30 : 5));
      else return;
      e.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [player]);

  const reading = view.case.wall_clock;
  const clock =
    reading &&
    clockAt({ cameraId: reading.source_id, local: reading.local_s, at: reading.at }, cams, second);

  const find = async (id: string) => {
    try {
      const path = await open({ filters: [{ name: text.videoFiles, extensions: [...videoExtensions] }] });
      if (typeof path === "string") onView(await api.relocateVideo(id, path));
    } catch (e) {
      onError(errorText(e));
    }
  };

  return (
    <>
      <header className="bar">
        <button onClick={onBack}>‹ {text.viewer.back}</button>
        <div>
          <div className="clock">{clock ? clock.slice(11) : hms(second)}</div>
          <div className="sub">
            {clock ? `${clock.slice(0, 10)}  ` : ""}
            {text.viewer.elapsed(hms(second), hms(player.total))}
          </div>
        </div>
        <button className="primary" onClick={() => player.setPlaying(!playing)} title="Space">
          {playing ? text.viewer.pause : text.viewer.play}
        </button>
        {[-30, -5, 5, 30].map((jump) => (
          <button key={jump} onClick={() => player.seek(player.T + jump)}>
            {jump > 0 ? "+" : "−"}
            {Math.abs(jump)}s
          </button>
        ))}
        <label className="chip">
          {text.viewer.speed}
          <select
            value={speed}
            onChange={(e) => {
              const value = Number(e.target.value);
              setSpeed(value);
              player.setSpeed(value);
            }}
          >
            {SPEEDS.map((s) => (
              <option key={s}>{s}</option>
            ))}
          </select>
        </label>
        <label className="chip">
          {text.viewer.listenTo}
          <select value={listenId ?? ""} onChange={(e) => player.setListen(e.target.value)}>
            {cams.map((c) => (
              <option key={c.id} value={c.id}>
                {c.label}
              </option>
            ))}
          </select>
        </label>
        <span className="grow" />
        <strong>{view.case.name}</strong>
      </header>
      <div className="viewer">
        <div className="left">
          <div className={`grid${big ? " solo" : ""}${cams.length === 1 ? " one" : ""}`}>
            {cams.map((cam) => (
              <Pane
                key={cam.id}
                cam={cam}
                player={player}
                file={view.files[cam.id]}
                listening={cam.id === listenId}
                big={cam.id === big}
                onBig={() => setBig(big === cam.id ? null : cam.id)}
                onFind={() => find(cam.id)}
              />
            ))}
          </div>
          <Strip view={view} player={player} />
        </div>
        <div className="right">
          <div className="row">
            <h2 className="grow">{text.viewer.cameras}</h2>
            <button onClick={onAddVideos}>{text.importing.addMore}</button>
          </div>
          {cams.map((cam) => (
            <CameraCard key={cam.id} view={view} cam={cam} cams={cams} onRemove={() => onRemove(cam.id)} />
          ))}
        </div>
      </div>
    </>
  );
}

interface PaneProps {
  cam: Camera;
  player: Player;
  file: CaseView["files"][string] | undefined;
  listening: boolean;
  big: boolean;
  onBig: () => void;
  onFind: () => void;
}

function Pane({ cam, player, file, listening, big, onBig, onFind }: PaneProps) {
  const [failed, setFailed] = useState(false);
  const recording = usePlayer(player, (p) => p.state(cam.id).inRange);
  const local = usePlayer(player, (p) => Math.floor(localAt(cam, p.T)));
  const attach = useCallback(
    (video: HTMLVideoElement | null) => player.attach(cam.id, video),
    [player, cam.id],
  );
  const missing = !file?.present && !file?.uses_copy;
  const off = !recording || failed || missing;

  return (
    <div className={`pane${listening ? " listen" : ""}${off ? " off" : ""}${big ? " big" : ""}`}>
      {file && !missing && (
        <video
          ref={attach}
          src={fileUrl(file.play_path)}
          preload="auto"
          muted
          playsInline
          onError={() => setFailed(true)}
          onLoadedData={() => setFailed(false)}
        />
      )}
      <div className="offmsg">
        {missing ? (
          <>
            {text.viewer.moved}
            <button onClick={onFind}>{text.viewer.find}</button>
          </>
        ) : failed ? (
          text.viewer.cannotLoad(cam.label)
        ) : (
          text.viewer.notRecording
        )}
      </div>
      <div className="top">
        <strong>{cam.label}</strong>
        <span className="lt">{recording ? hms(local) : ""}</span>
        <span className="grow" />
        <button onClick={() => player.setListen(cam.id)}>{text.viewer.listen}</button>
        <button onClick={onBig}>{big ? text.viewer.showAll : text.viewer.enlarge}</button>
      </div>
    </div>
  );
}

function Strip({ view, player }: { view: CaseView; player: Player }) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const head = useRef<HTMLDivElement>(null);
  const tracks = view.case.sync?.tracks ?? [];

  useEffect(() => {
    const draw = () => {
      const el = box.current;
      const cv = canvas.current;
      if (!el || !cv) return;
      const w = el.clientWidth;
      const h = el.clientHeight;
      const r = window.devicePixelRatio || 1;
      cv.width = Math.max(1, Math.round(w * r));
      cv.height = Math.max(1, Math.round(h * r));
      const g = cv.getContext("2d");
      if (!g) return;
      g.setTransform(r, 0, 0, r, 0, 0);
      g.clearRect(0, 0, w, h);
      const rowH = h / Math.max(1, tracks.length);
      tracks.forEach((track, i) => {
        g.fillStyle = TRACK_COLORS[i % TRACK_COLORS.length];
        stripColumns(track.loudness, track.offset_s, track.rate, player.total, w).forEach((level, x) => {
          if (level < 0) return;
          const barH = Math.max(1, (level / 9) * (rowH - 3));
          g.globalAlpha = 0.35 + (0.65 * level) / 9;
          g.fillRect(x, (i + 1) * rowH - 1 - barH, 1, barH);
        });
      });
      g.globalAlpha = 1;
    };
    draw();
    const observer = new ResizeObserver(draw);
    if (box.current) observer.observe(box.current);
    return () => observer.disconnect();
  }, [tracks, player]);

  useEffect(
    () =>
      player.subscribe(() => {
        if (head.current) head.current.style.left = `${(player.T / (player.total || 1)) * 100}%`;
      }),
    [player],
  );

  return (
    <div
      className="strip"
      ref={box}
      title={text.viewer.stripTitle}
      onClick={(e) => {
        const b = e.currentTarget.getBoundingClientRect();
        player.seek(((e.clientX - b.left) / b.width) * player.total);
      }}
    >
      <canvas ref={canvas} />
      <div className="head" ref={head} />
    </div>
  );
}

interface CardProps {
  view: CaseView;
  cam: Camera;
  cams: Camera[];
  onRemove: () => void;
}

function CameraCard({ view, cam, cams, onRemove }: CardProps) {
  const sync = view.case.sync;
  const placement = sync?.placements.find((p) => p.source_id === cam.id);
  if (!sync || !placement) return null;
  const trackIndex = sync.tracks.findIndex((t) => t.id === placement.track_id);
  const lead = placement.track_id !== cam.id && cams.find((c) => c.id === placement.track_id);
  const doubtful = placement.quality === "low" || placement.quality === "no_audio";
  const drift = text.sync.drift[placement.drift_status];
  return (
    <div className="cam">
      <div className="row">
        <span className="dot" style={{ background: TRACK_COLORS[Math.max(0, trackIndex) % TRACK_COLORS.length] }} />
        <span className="name grow">{cam.label}</span>
        <button onClick={onRemove}>{text.importing.remove}</button>
      </div>
      <div className="note mono">
        {cam.offset === 0 ? text.sync.startsFirst : text.sync.starts(signedSeconds(cam.offset))}
      </div>
      <div className={doubtful ? "warn" : "note"}>{text.sync.quality[placement.quality]}</div>
      {drift && <div className={placement.drift_status === "unstable" ? "warn" : "note"}>{drift}</div>}
      {lead && <div className="note">{text.sync.sameSound(lead.label)}</div>}
      {view.files[cam.id]?.uses_copy && <div className="note">{text.viewer.playbackCopy}</div>}
    </div>
  );
}
