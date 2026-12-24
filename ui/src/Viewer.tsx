import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type CaseView, fileUrl, type WallClock } from "./api";
import { camerasOf, firstToHear, TRACK_COLORS, videoExtensions } from "./cameras";
import { troubleWatch } from "./measure";
import { Player } from "./player";
import { errorText, text } from "./text";
import { TranscriptPanel } from "./TranscriptPanel";
import type { CaseStore, Speech } from "./caseStore";
import { ExportDialog } from "./ExportDialog";
import { FlagsPanel } from "./FlagsPanel";
import { anchorFor, type PlacedFlag, placedFlags } from "./flags";
import type { ComputerStore } from "./computerStore";
import { ModelsDialog } from "./ModelsDialog";
import {
  type Camera,
  clockAt,
  hms,
  inRange,
  localAt,
  manualOffsetFor,
  signedSeconds,
  stripColumns,
} from "./timeline";
import { usePlayer } from "./usePlayer";

const SPEEDS = [0.5, 1, 1.5, 2, 3];

interface Props {
  view: CaseView;
  /** The open case; every change to it is asked of this. */
  store: CaseStore;
  /** This computer's settings and speech models. */
  computer: ComputerStore;
  speech: Speech | null;
  onBack: () => void;
  onAddVideos: () => void;
  onRemove: (id: string) => void;
}

/** Lines of picture in a smaller playback copy. */
const SMALL_HEIGHT = 360;

export function Viewer({ view, store, computer, speech, onBack, onAddVideos, onRemove }: Props) {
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
  const [placing, setPlacing] = useState<string | null>(null);
  const [choosingModel, setChoosingModel] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [freshFlag, setFreshFlag] = useState<string | null>(null);
  const flags = useMemo(() => placedFlags(view.case.flags ?? [], cams), [view.case.flags, cams]);

  /** Flags the moment now showing, against the video being listened to. */
  const flagNow = useCallback(async () => {
    const anchor = anchorFor(cams, player.listenId, player.T);
    if (!anchor) return store.report(text.flags.nowhere);
    setFreshFlag(await store.flag(anchor.sourceId, anchor.local, "", null));
  }, [cams, player, store]);
  const [stills, setStills] = useState<string[]>([]);
  const [struggling, setStruggling] = useState(false);
  const [toldOnce, setToldOnce] = useState(false);

  useEffect(() => player.setStills(stills), [player, stills]);

  // Watches whether the cameras keep in step, to offer a lighter way of playing.
  useEffect(() => {
    const inTrouble = troubleWatch();
    return player.subscribe(() => {
      if (inTrouble(player.apart())) setStruggling(true);
    });
  }, [player]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName.toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;
      if (e.code === "Space") player.setPlaying(!player.playing);
      else if (e.code === "KeyF" && !e.metaKey && !e.ctrlKey && !e.altKey) void flagNow();
      else if (e.code === "ArrowLeft") player.seek(player.T - (e.shiftKey ? 30 : 5));
      else if (e.code === "ArrowRight") player.seek(player.T + (e.shiftKey ? 30 : 5));
      else return;
      e.preventDefault();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [player, flagNow]);

  const reading = view.case.wall_clock;
  const clock =
    reading &&
    clockAt({ cameraId: reading.source_id, local: reading.local_s, at: reading.at }, cams, second);

  const find = async (id: string) => {
    try {
      const path = await open({ filters: [{ name: text.videoFiles, extensions: [...videoExtensions] }] });
      if (typeof path === "string") await store.relocate(id, path);
    } catch (e) {
      store.report(errorText(e));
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
        <button onClick={() => setExporting(true)}>{text.exporting.open}</button>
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
                noPicture={store.picture(cam.id) === "none"}
                onCopy={() => void store.makeCopies([cam.id], null)}
                listening={cam.id === listenId}
                big={cam.id === big}
                onBig={() => setBig(big === cam.id ? null : cam.id)}
                onFind={() => find(cam.id)}
              />
            ))}
          </div>
          <Strip view={view} player={player} flags={flags} />
        </div>
        <div className="right">
          <TranscriptPanel
            view={view}
            cams={cams}
            player={player}
            store={store}
            speech={speech}
            onModels={() => setChoosingModel(true)}
            onFlag={async (sourceId, line) =>
              setFreshFlag(await store.flag(sourceId, line.start_s, "", { source_id: sourceId, first: line.first }))
            }
          />
          <div className="cards">
          <FlagsPanel
            flags={flags}
            quotes={store.state.quotes}
            player={player}
            store={store}
            fresh={freshFlag}
            onFlagNow={() => void flagNow()}
          />
          <div className="row">
            <h2 className="grow">{text.viewer.cameras}</h2>
            <button onClick={onAddVideos}>{text.importing.addMore}</button>
          </div>
          {struggling && !toldOnce && (
            <div className="cam">
              <div className="warn">{text.smooth.struggling}</div>
              <button
                onClick={() => {
                  setToldOnce(true);
                  void store.makeCopies(cams.map((c) => c.id), SMALL_HEIGHT);
                }}
              >
                {text.smooth.smaller}
              </button>
              <div className="note">{text.smooth.smallerHint}</div>
              <button
                onClick={() => {
                  setToldOnce(true);
                  const moving = [listenId, cams.find((c) => c.id !== listenId)?.id];
                  setStills(cams.map((c) => c.id).filter((id) => !moving.includes(id)));
                }}
              >
                {text.smooth.stills}
              </button>
              <div className="note">{text.smooth.stillsHint}</div>
              <button className="link" onClick={() => setToldOnce(true)}>
                {text.smooth.dismiss}
              </button>
            </div>
          )}
          {placing ? (
            <Placing
              key={placing}
              view={view}
              cam={cams.find((c) => c.id === placing)!}
              player={player}
              onDone={() => setPlacing(null)}
              onPlace={(id, offsetS) => void store.place(id, offsetS)}
            />
          ) : (
            cams.map((cam) => (
              <CameraCard
                key={cam.id}
                view={view}
                cam={cam}
                cams={cams}
                still={stills.includes(cam.id)}
                onStill={(on) => setStills(on ? [...stills, cam.id] : stills.filter((id) => id !== cam.id))}
                onRemove={() => onRemove(cam.id)}
                onPlace={() => setPlacing(cam.id)}
                onCopy={(maxHeight) => void store.makeCopies([cam.id], maxHeight)}
                onOriginal={() => void store.dropCopy(cam.id)}
              />
            ))
          )}
          {!placing && <ClockPanel view={view} cams={cams} player={player} store={store} />}
          </div>
        </div>
      </div>
      {exporting && <ExportDialog view={view} listenId={listenId} onClose={() => setExporting(false)} />}
      {choosingModel && (
        <ModelsDialog store={store} computer={computer} language={view.case.language ?? null} onClose={() => setChoosingModel(false)} />
      )}
    </>
  );
}

interface PaneProps {
  cam: Camera;
  player: Player;
  file: CaseView["files"][string] | undefined;
  listening: boolean;
  big: boolean;
  /** Whether this computer is known not to show this video's picture. */
  noPicture: boolean;
  onBig: () => void;
  onFind: () => void;
  onCopy: () => void;
}

function Pane({ cam, player, file, listening, big, noPicture, onBig, onFind, onCopy }: PaneProps) {
  const [failed, setFailed] = useState(false);
  const recording = usePlayer(player, (p) => p.recording(cam.id));
  const local = usePlayer(player, (p) => Math.floor(localAt(cam, p.T)));
  const attach = useCallback(
    (video: HTMLVideoElement | null) => player.attach(cam.id, video),
    [player, cam.id],
  );
  const missing = !file?.present && !file?.uses_copy;
  const off = !recording || failed || missing || noPicture;

  return (
    <div className={`pane${listening ? " listen" : ""}${off ? " off" : ""}${big ? " big" : ""}`}>
      {file && !missing && (
        <video
          // A playback copy that appears or goes is loaded as a new video.
          key={file.play_path}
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
        ) : noPicture ? (
          <>
            {text.picture.noPicture}
            <button onClick={onCopy}>{text.picture.makeCopy}</button>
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

function Strip({ view, player, flags }: { view: CaseView; player: Player; flags: PlacedFlag[] }) {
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
      {flags.map(
        ({ flag, T }) =>
          T !== null && (
            <div
              key={flag.id}
              className="flagmark"
              style={{ left: `${(T / (player.total || 1)) * 100}%` }}
              title={text.flags.mark(hms(T), flag.note)}
              onClick={(e) => {
                e.stopPropagation();
                player.seek(T);
              }}
            />
          ),
      )}
      <div className="head" ref={head} />
    </div>
  );
}

interface CardProps {
  view: CaseView;
  cam: Camera;
  cams: Camera[];
  still: boolean;
  onStill: (on: boolean) => void;
  onRemove: () => void;
  onPlace: () => void;
  onCopy: (maxHeight: number | null) => void;
  onOriginal: () => void;
}

function CameraCard({ view, cam, cams, still, onStill, onRemove, onPlace, onCopy, onOriginal }: CardProps) {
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
      <div className="row">
        <button className="link" onClick={onPlace}>
          {text.place.open}
        </button>
        {view.files[cam.id]?.uses_copy ? (
          <button className="link" onClick={onOriginal}>
            {text.smooth.original}
          </button>
        ) : (
          <button className="link" onClick={() => onCopy(SMALL_HEIGHT)}>
            {text.smooth.smallCopy}
          </button>
        )}
      </div>
      <label className="chip">
        <input type="checkbox" checked={still} onChange={(e) => onStill(e.target.checked)} />
        {text.smooth.still}
      </label>
    </div>
  );
}

const NUDGES = [-1, -0.1, -1 / 30, 1 / 30, 0.1, 1];

interface PlacingProps {
  view: CaseView;
  cam: Camera;
  player: Player;
  onDone: () => void;
  onPlace: (id: string, offsetS: number | null) => void;
}

/** Moves one camera earlier or later while it plays beside the others. */
function Placing({ view, cam, player, onDone, onPlace }: PlacingProps) {
  const [measured] = useState(cam.offset);
  const [offset, setOffset] = useState(cam.offset);
  const first = player.cams.find((c) => c.id === view.case.sources[0]?.id) ?? player.cams[0];
  const move = (to: number) => {
    setOffset(to);
    player.setOffset(cam.id, to);
  };
  const leave = () => {
    player.setOffset(cam.id, measured);
    onDone();
  };
  return (
    <div className="cam">
      <h2>{text.place.title(cam.label)}</h2>
      <div className="note">{text.place.hint}</div>
      <div className="mono">{text.place.start(signedSeconds(offset - first.offset))}</div>
      <div className="row">
        {NUDGES.map((n) => (
          <button key={n} onClick={() => move(offset + n)} title={n < 0 ? text.place.earlier : text.place.later}>
            {n < 0 ? "−" : "+"}
            {Math.abs(n) < 0.05 ? "1 frame" : `${Math.abs(n)} s`}
          </button>
        ))}
      </div>
      <div className="row">
        <button
          className="primary"
          disabled={cam.id === first.id}
          onClick={() => {
            onPlace(cam.id, manualOffsetFor(first, offset));
            onDone();
          }}
        >
          {text.place.save}
        </button>
        <button onClick={leave}>{text.place.cancel}</button>
      </div>
      {cam.id in view.case.manual_offsets && (
        <button
          className="link"
          onClick={() => {
            onPlace(cam.id, null);
            onDone();
          }}
        >
          {text.place.measured}
        </button>
      )}
    </div>
  );
}

interface ClockProps {
  view: CaseView;
  cams: Camera[];
  player: Player;
  store: CaseStore;
}

/** Ties the timeline to the date and time burned into one of the videos. */
function ClockPanel({ view, cams, player, store }: ClockProps) {
  const [open, setOpen] = useState(false);
  const [cameraId, setCameraId] = useState(player.listenId ?? cams[0]?.id ?? "");
  const [date, setDate] = useState("");
  const [time, setTime] = useState("");
  const reading = view.case.wall_clock;
  const from = reading && cams.find((c) => c.id === reading.source_id);
  const save = (next: WallClock | null) => store.setClock(next).then((saved) => void (saved && setOpen(false)));
  const use = () => {
    const cam = cams.find((c) => c.id === cameraId);
    if (!cam || !inRange(cam, player.T)) return store.report(text.clock.notRecording);
    player.setPlaying(false);
    const at = `${date}T${time.length === 5 ? `${time}:00` : time}`;
    void save({ source_id: cam.id, local_s: localAt(cam, player.T), at });
  };
  return (
    <div className="cam">
      <h2>{text.clock.title}</h2>
      {reading && from ? (
        <div className="note">{text.clock.reading(from.label, reading.at)}</div>
      ) : (
        <div className="note">{text.clock.none}</div>
      )}
      {open ? (
        <div className="form">
          <div className="note">{text.clock.hint}</div>
          <label>
            {text.clock.camera}
            <select value={cameraId} onChange={(e) => setCameraId(e.target.value)}>
              {cams.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            {text.clock.date}
            <input type="date" value={date} onChange={(e) => setDate(e.target.value)} />
          </label>
          <label>
            {text.clock.time}
            <input type="time" step={1} value={time} onChange={(e) => setTime(e.target.value)} />
          </label>
          <div className="row">
            <button className="primary" disabled={!date || !time} onClick={use}>
              {text.clock.save}
            </button>
            <button onClick={() => setOpen(false)}>{text.clock.cancel}</button>
          </div>
        </div>
      ) : (
        <div className="row">
          <button className="link" onClick={() => setOpen(true)}>
            {text.clock.set}
          </button>
          {reading && (
            <button className="link" onClick={() => void save(null)}>
              {text.clock.clear}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
