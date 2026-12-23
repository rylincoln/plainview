import { useEffect, useMemo, useRef, useState } from "react";
import type { CaseView } from "./api";
import type { CaseStore, Speech } from "./caseStore";
import type { Player } from "./player";
import { text } from "./text";
import { type Camera, hms } from "./timeline";
import { lineAt, linesOf, matches, totals, transcribedFor } from "./transcript";
import { usePlayer } from "./usePlayer";

interface Props {
  view: CaseView;
  cams: Camera[];
  player: Player;
  store: CaseStore;
  speech: Speech | null;
  /** Opens the choice of speech model. */
  onModels: () => void;
}

/** What is said on the camera being listened to, following playback. */
export function TranscriptPanel({ view, cams, player, store, speech, onModels }: Props) {
  const listenId = usePlayer(player, (p) => p.listenId);
  const sourceId = transcribedFor(view.case.sync, speech?.tracks ?? [], listenId);
  const transcript = sourceId ? store.state.transcripts[sourceId] : undefined;
  const cam = cams.find((c) => c.id === sourceId);
  const lines = useMemo(() => (transcript && cam ? linesOf(transcript, cam) : []), [transcript, cam]);
  const current = usePlayer(player, (p) => lineAt(lines, p.T));

  const [query, setQuery] = useState("");
  const found = useMemo(() => matches(lines, query), [lines, query]);
  const [at, setAt] = useState(0);
  useEffect(() => setAt(0), [query, sourceId]);

  const list = useRef<HTMLDivElement>(null);
  const hovered = useRef(false);
  const show = (index: number) =>
    list.current?.querySelector(`[data-line="${index}"]`)?.scrollIntoView({ block: "center" });
  // The line being said is kept in view, unless the reader is looking elsewhere.
  useEffect(() => {
    if (current >= 0 && !hovered.current) show(current);
  }, [current, lines]);

  const go = (step: number) => {
    if (!found.length) return;
    const next = (at + step + found.length) % found.length;
    setAt(next);
    show(found[next]);
    player.seek(lines[found[next]].start);
  };

  const progress = speech && totals(speech.tracks);
  const track = speech?.tracks.find((t) => t.source_id === sourceId);
  const unfinished = !!speech && speech.tracks.some((t) => !t.complete);
  const silent = !!listenId && !view.case.sources.find((s) => s.id === listenId)?.has_audio;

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
          unfinished && (
            <button onClick={onModels}>{progress && progress.done > 0 ? text.speech.carryOn : text.speech.start}</button>
          )
        )}
      </div>
      {lines.length > 0 && (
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
          {lines.map((line, i) => (
            <div
              key={i}
              data-line={i}
              className={`line${i === current ? " now" : ""}${line.low ? " low" : ""}${found.includes(i) ? " hit" : ""}`}
              title={line.low ? text.speech.unsure : undefined}
              onClick={() => player.seek(line.start)}
            >
              <span className="lt">{hms(line.start)}</span>
              <span>{line.text}</span>
            </div>
          ))}
          {track && !track.complete && <div className="note">{text.speech.partial}</div>}
        </div>
      )}
    </div>
  );
}
