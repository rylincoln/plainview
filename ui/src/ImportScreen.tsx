import type { CaseView, ImportEvent, Stage } from "./api";
import { text } from "./text";
import { signedSeconds } from "./timeline";

export type Progress = Extract<ImportEvent, { kind: "progress" }>;

interface Props {
  view: CaseView;
  progress: Progress | null;
  stopping: boolean;
  dropOver: boolean;
  onBack: () => void;
  onAdd: () => void;
  onResume: () => void;
  onStop: () => void;
  onRemove: (id: string) => void;
}

const ORDER: Stage[] = ["fingerprint", "decode", "sync"];

/** What to say about one video while the import is at `progress`. */
function statusOf(view: CaseView, id: string, progress: Progress | null): { label: string; share: number | null } {
  const source = view.case.sources.find((s) => s.id === id);
  if (!view.importing || !progress) {
    return { label: view.case.sync ? text.importing.done : text.importing.waiting, share: null };
  }
  if (progress.source_id === id) {
    const share = progress.total > 0 ? progress.done / progress.total : 0;
    return { label: text.importing.stage[progress.stage], share };
  }
  if (progress.stage === "sync") return { label: text.importing.stage.sync, share: null };
  // Videos are worked through in order, stage by stage.
  const at = view.case.sources.findIndex((s) => s.id === progress.source_id);
  const mine = view.case.sources.findIndex((s) => s.id === id);
  const before = mine < at;
  const stage = ORDER[ORDER.indexOf(progress.stage) + (before ? 1 : 0)];
  const waitingFor = before ? stage : progress.stage;
  return { label: source ? `${text.importing.waiting}: ${text.importing.stage[waitingFor].toLowerCase()}` : "", share: null };
}

export function ImportScreen(props: Props) {
  const { view, progress, stopping, dropOver } = props;
  const sources = view.case.sources;
  const busy = view.importing;
  return (
    <>
      <header className="bar">
        <button onClick={props.onBack}>‹ {text.viewer.back}</button>
        <strong>{view.case.name}</strong>
      </header>
      <div className="page">
        {busy ? (
          <>
            <h1>{text.importing.working}</h1>
            <p className="muted">{text.importing.workingHint}</p>
            <button onClick={props.onStop} disabled={stopping}>
              {stopping ? text.importing.stopping : text.importing.stop}
            </button>
          </>
        ) : (
          <>
            {sources.length > 0 && view.needs_import && (
              <div className="row">
                <span className="warn grow">{text.importing.unfinished}</span>
                <button className="primary" onClick={props.onResume}>
                  {text.importing.resume}
                </button>
              </div>
            )}
            <div className={`drop${dropOver ? " over" : ""}`}>
              <strong>{text.importing.drop}</strong>
              <span className="muted">{text.importing.or}</span>
              <button className="primary" onClick={props.onAdd}>
                {sources.length ? text.importing.addMore : text.importing.add}
              </button>
            </div>
          </>
        )}
        {sources.length > 0 && <h2 style={{ marginTop: 18 }}>{text.importing.videos}</h2>}
        {sources.map((source) => {
          const status = statusOf(view, source.id, progress);
          const placement = view.case.sync?.placements.find((p) => p.source_id === source.id);
          return (
            <div className="card" key={source.id}>
              <div className="row">
                <strong className="grow path">{source.file_name}</strong>
                <span className="note">{status.label}</span>
                {!busy && <button onClick={() => props.onRemove(source.id)}>{text.importing.remove}</button>}
              </div>
              <div className="note path">{source.path}</div>
              {status.share !== null && (
                <div className="progress">
                  <div style={{ width: `${Math.round(status.share * 100)}%` }} />
                </div>
              )}
              {placement && !busy && (
                <div className={placement.quality === "good" || placement.quality === "manual" ? "note" : "warn"}>
                  {placement.offset_s === 0 ? text.sync.startsFirst : text.sync.starts(signedSeconds(placement.offset_s))}
                  {". "}
                  {text.sync.quality[placement.quality]}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </>
  );
}
