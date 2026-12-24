import { ask } from "@tauri-apps/plugin-dialog";
import { type MouseEvent, useEffect, useMemo, useRef, useState } from "react";
import type { Aside, CaseView } from "./api";
import type { CaseStore, Speech } from "./caseStore";
import type { Player } from "./player";
import { SetAsideDialog } from "./SetAsideDialog";
import { SpeakersDialog } from "./SpeakersDialog";
import { text } from "./text";
import { type Camera, hms } from "./timeline";
import { hasWork, lineAt, matches, picked, type Placed, placed, totals, transcribedFor } from "./transcript";
import { usePlayer } from "./usePlayer";

interface Props {
  view: CaseView;
  cams: Camera[];
  player: Player;
  store: CaseStore;
  speech: Speech | null;
  /** Opens the choice of speech model. */
  onModels: () => void;
  /** Flags the moment a line of the video `sourceId`'s transcript begins. */
  onFlag: (sourceId: string, line: Placed) => void;
}

/** The value of the speaker chooser that opens the list of speakers. */
const EDIT_SPEAKERS = "+";
const MIXED = "?";

/**
 * What is said on the camera being listened to, following playback, and
 * where the reviewer corrects it and says who spoke.
 */
export function TranscriptPanel({ view, cams, player, store, speech, onModels, onFlag }: Props) {
  const listenId = usePlayer(player, (p) => p.listenId);
  const sourceId = transcribedFor(view.case.sync, speech?.tracks ?? [], listenId);
  const heard = sourceId ? store.state.lines[sourceId] : undefined;
  const cam = cams.find((c) => c.id === sourceId);
  const lines = useMemo(() => (heard && cam ? placed(heard, cam) : []), [heard, cam]);
  const current = usePlayer(player, (p) => lineAt(lines, p.T));
  const speakers = view.case.speakers ?? [];

  const [query, setQuery] = useState("");
  const found = useMemo(() => matches(lines, query), [lines, query]);
  const [at, setAt] = useState(0);

  // Lines are known by their first word, which stays put as others change.
  const [picks, setPicks] = useState<number[]>([]);
  const [anchor, setAnchor] = useState<number | null>(null);
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState("");
  const [splitting, setSplitting] = useState<number | null>(null);
  const [naming, setNaming] = useState(false);
  // Work set aside when this transcript was made again. It is looked for
  // again whenever the lines change, which putting it back makes them do.
  const [aside, setAside] = useState<Aside[]>([]);
  const [restoring, setRestoring] = useState(false);
  useEffect(() => {
    let wanted = true;
    setAside([]);
    if (sourceId && heard?.length) void store.setAside(sourceId).then((found) => wanted && setAside(found));
    return () => {
      wanted = false;
    };
  }, [store, sourceId, heard]);
  useEffect(() => {
    setAt(0);
    setPicks([]);
    setAnchor(null);
    setEditing(null);
    setSplitting(null);
  }, [sourceId]);
  useEffect(() => setAt(0), [query]);

  const chosen = lines.filter((l) => picks.includes(l.first));
  const one = chosen.length === 1 ? chosen[0] : null;
  const busy = editing !== null || splitting !== null;

  const list = useRef<HTMLDivElement>(null);
  const hovered = useRef(false);
  const show = (index: number) =>
    list.current?.querySelector(`[data-line="${index}"]`)?.scrollIntoView({ block: "center" });
  // The line being said is kept in view, unless the reader is looking or
  // working elsewhere.
  useEffect(() => {
    if (current >= 0 && !hovered.current && !busy) show(current);
  }, [current, lines, busy]);

  const go = (step: number) => {
    if (!found.length) return;
    const next = (at + step + found.length) % found.length;
    setAt(next);
    show(found[next]);
    player.seek(lines[found[next]].start);
  };

  const pick = (e: MouseEvent, line: Placed) => {
    if (busy) return;
    if (e.shiftKey && anchor !== null) return setPicks(picked(lines, anchor, line.first));
    setAnchor(line.first);
    if (e.metaKey || e.ctrlKey) {
      return setPicks(picks.includes(line.first) ? picks.filter((f) => f !== line.first) : [...picks, line.first]);
    }
    setPicks([line.first]);
    player.seek(line.start);
  };

  const correct = (line: Placed) => {
    setSplitting(null);
    setPicks([line.first]);
    setAnchor(line.first);
    setDraft(line.text);
    setEditing(line.first);
  };
  // The box going away can count as leaving it, which keeps what is in it:
  // that must not keep a change twice, or keep one that Escape gave up.
  const settled = useRef(false);
  useEffect(() => {
    settled.current = false;
  }, [editing]);
  const keep = () => {
    const line = lines.find((l) => l.first === editing);
    if (settled.current || !line || !sourceId) return;
    settled.current = true;
    setEditing(null);
    if (draft.trim() !== line.text) void store.editLine(sourceId, line.first, draft);
  };
  const giveUp = () => {
    settled.current = true;
    setEditing(null);
  };

  const label = (value: string) => {
    if (value === EDIT_SPEAKERS) return setNaming(true);
    if (!sourceId || !chosen.length) return;
    void store.labelLines(
      sourceId,
      chosen.map((l) => l.first),
      value || null,
    );
  };
  const spoken = new Set(chosen.map((l) => l.speaker ?? ""));
  const nameOf = (id: string | null) => speakers.find((s) => s.id === id)?.name;

  const progress = speech && totals(speech.tracks);
  const track = speech?.tracks.find((t) => t.source_id === sourceId);
  const unfinished = !!speech && speech.tracks.some((t) => !t.complete);
  const silent = !!listenId && !view.case.sources.find((s) => s.id === listenId)?.has_audio;

  const redo = async () => {
    if (!sourceId) return;
    const sure = await ask(hasWork(lines) ? text.speech.redoConfirmWork : text.speech.redoConfirm);
    if (sure) await store.redoTranscript(sourceId);
  };

  return (
    <div className="transcript">
      <div className="row">
        <h2 className="grow">{text.speech.title}</h2>
        {speech?.running ? (
          <>
            <span className="note">
              {speech.loading || !progress
                ? text.speech.loading
                : text.speech.running(Math.floor((progress.done / (progress.total || 1)) * 100))}
              {speech.leftS !== null && ` · ${text.speech.left(Math.round(speech.leftS / 60))}`}
            </span>
            <button onClick={() => store.stopSpeech()}>{text.speech.stop}</button>
          </>
        ) : (
          <>
            {track?.complete && (
              <button onClick={() => void redo()} title={text.speech.redoHint}>
                {text.speech.redo}
              </button>
            )}
            {unfinished && (
              <button onClick={onModels}>
                {progress && progress.done > 0 ? text.speech.carryOn : text.speech.start}
              </button>
            )}
          </>
        )}
      </div>
      {lines.length > 0 && (
        <>
          <div className="note">{text.speech.machine}</div>
          <div className="row">
            <input
              type="text"
              className="grow"
              placeholder={text.speech.search}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && go(e.shiftKey ? -1 : 1)}
            />
            {query && <span className="note">{text.speech.found(found.length ? at + 1 : 0, found.length)}</span>}
            <button disabled={!found.length} onClick={() => go(-1)} title={text.speech.previous}>
              ‹
            </button>
            <button disabled={!found.length} onClick={() => go(1)} title={text.speech.next}>
              ›
            </button>
            <button onClick={() => setNaming(true)}>{text.speech.editSpeakers}</button>
          </div>
        </>
      )}
      {aside.length > 0 && track?.complete && !speech?.running && (
        <div className="row">
          <span className="note grow">{text.setAside.offer}</span>
          <button onClick={() => setRestoring(true)}>{text.setAside.open}</button>
        </div>
      )}
      {chosen.length > 0 && sourceId && (
        <div className="row bar">
          {chosen.length > 1 && <span className="note">{text.speech.picked(chosen.length)}</span>}
          <select
            value={spoken.size > 1 ? MIXED : [...spoken][0]}
            disabled={busy}
            onChange={(e) => label(e.target.value)}
          >
            {spoken.size > 1 && (
              <option value={MIXED} disabled>
                {text.speech.mixed}
              </option>
            )}
            <option value="">{text.speech.noSpeaker}</option>
            {speakers.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
            <option value={EDIT_SPEAKERS}>{text.speech.editSpeakers}</option>
          </select>
          {one && (
            <>
              <button disabled={busy} onClick={() => correct(one)}>
                {text.speech.correct}
              </button>
              <button
                disabled={busy || one.words.length < 2 || one.end - one.first < 2}
                onClick={() => setSplitting(one.first)}
              >
                {text.speech.split}
              </button>
              <button
                disabled={busy || lines[lines.length - 1].first === one.first}
                onClick={() => void store.mergeLine(sourceId, one.first)}
              >
                {text.speech.join}
              </button>
              <button disabled={busy} onClick={() => onFlag(sourceId, one)}>
                {text.flags.line}
              </button>
            </>
          )}
          {editing !== null && <span className="note">{text.speech.correctHint}</span>}
          {splitting !== null && (
            <>
              <span className="note">{text.speech.splitHint}</span>
              <button onClick={() => setSplitting(null)}>{text.speech.cancel}</button>
            </>
          )}
        </div>
      )}
      {one?.edited && sourceId && !busy && (
        <div className="row">
          <span className="note grow">{text.speech.heard(one.machine_text)}</span>
          <button onClick={() => void store.editLine(sourceId, one.first, null)}>{text.speech.putBack}</button>
        </div>
      )}
      {lines.length === 0 ? (
        <div className="note">
          {silent ? text.speech.noAudio : speech?.tracks.some((t) => t.done_s > 0) ? text.speech.noneHere : text.speech.none}
        </div>
      ) : (
        <div
          className="lines"
          ref={list}
          onMouseEnter={() => (hovered.current = true)}
          onMouseLeave={() => (hovered.current = false)}
        >
          {lines.map((line, i) => {
            const who = nameOf(line.speaker);
            const classes = [
              "line",
              i === current && "now",
              line.low && "low",
              found.includes(i) && "hit",
              picks.includes(line.first) && "picked",
            ];
            return (
              <div
                key={line.first}
                data-line={i}
                className={classes.filter(Boolean).join(" ")}
                title={line.low ? text.speech.unsure : undefined}
                // A shift-click would otherwise select the text between.
                onMouseDown={(e) => e.shiftKey && e.preventDefault()}
                onClick={(e) => pick(e, line)}
                onDoubleClick={() => !busy && correct(line)}
              >
                <span className="lt">{hms(line.start)}</span>
                <span className="said">
                  {who && <strong className="who">{who}: </strong>}
                  {editing === line.first ? (
                    <textarea
                      autoFocus
                      rows={2}
                      value={draft}
                      onChange={(e) => setDraft(e.target.value)}
                      onClick={(e) => e.stopPropagation()}
                      onBlur={keep}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          keep();
                        } else if (e.key === "Escape") giveUp();
                      }}
                    />
                  ) : splitting === line.first && sourceId ? (
                    line.words.map((word, k) => (
                      <button
                        key={k}
                        className="word"
                        disabled={k === 0}
                        onClick={(e) => {
                          e.stopPropagation();
                          setSplitting(null);
                          void store.splitLine(sourceId, line.first, k);
                        }}
                      >
                        {word}
                      </button>
                    ))
                  ) : (
                    line.text
                  )}
                  {line.edited && editing !== line.first && <span className="mark">{text.speech.corrected}</span>}
                </span>
              </div>
            );
          })}
          {track && !track.complete && <div className="note">{text.speech.partial}</div>}
        </div>
      )}
      {naming && <SpeakersDialog store={store} speakers={speakers} onClose={() => setNaming(false)} />}
      {restoring && sourceId && (
        <SetAsideDialog
          store={store}
          sourceId={sourceId}
          aside={aside}
          speakers={speakers}
          onClose={() => setRestoring(false)}
        />
      )}
    </div>
  );
}
