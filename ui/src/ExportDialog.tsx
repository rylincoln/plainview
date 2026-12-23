import { save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, type CaseView, type ExportFormat, type ExportWhat } from "./api";
import { fileName } from "./flags";
import { errorText, text } from "./text";

interface Props {
  view: CaseView;
  /** The video chosen to begin with. */
  listenId: string | null;
  onClose: () => void;
}

const EXTENSION: Record<ExportFormat, string> = { pdf: "pdf", text: "txt", csv: "csv" };

/** Writing a transcript or the flags to a file for someone else to read. */
export function ExportDialog({ view, listenId, onClose }: Props) {
  const heard = view.case.sources.filter((s) => s.has_audio);
  const [kind, setKind] = useState<ExportWhat["kind"]>("transcript");
  const [sourceId, setSourceId] = useState(heard.find((s) => s.id === listenId)?.id ?? heard[0]?.id ?? "");
  const [result, setResult] = useState<{ ok: boolean; message: string } | null>(null);
  const [busy, setBusy] = useState(false);

  const source = heard.find((s) => s.id === sourceId);
  const what: ExportWhat | null =
    kind === "transcript" ? (source ? { kind, source_id: source.id } : null) : { kind };
  const subject =
    kind === "transcript"
      ? text.exporting.nameOne(source?.file_name ?? "")
      : kind === "all_transcripts"
        ? text.exporting.nameAll
        : text.exporting.nameFlags;

  const write = async (format: ExportFormat) => {
    if (!what) return;
    setResult(null);
    try {
      const extension = EXTENSION[format];
      const to = await save({
        defaultPath: `${fileName(`${view.case.name} - ${subject}`)}.${extension}`,
        filters: [{ name: text.exporting.format[format], extensions: [extension] }],
      });
      if (!to) return;
      setBusy(true);
      await api.exportFile(what, format, to);
      setResult({ ok: true, message: text.exporting.saved(to) });
    } catch (e) {
      setResult({ ok: false, message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const choice = (value: ExportWhat["kind"], label: string) => (
    <label className="row">
      <input type="radio" name="what" checked={kind === value} onChange={() => setKind(value)} />
      {label}
    </label>
  );

  return (
    <div className="overlay" onClick={onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2>{text.exporting.title}</h2>
        <div className="note">{text.exporting.intro}</div>
        {choice("transcript", text.exporting.one)}
        {kind === "transcript" && (
          <select value={sourceId} onChange={(e) => setSourceId(e.target.value)}>
            {heard.map((s) => (
              <option key={s.id} value={s.id}>
                {s.file_name}
              </option>
            ))}
          </select>
        )}
        {choice("all_transcripts", text.exporting.all)}
        {choice("flags", text.exporting.flags)}
        <div className="row">
          <button className="primary" disabled={busy || !what} onClick={() => void write("pdf")}>
            {text.exporting.save(text.exporting.format.pdf)}
          </button>
          <button disabled={busy || !what} onClick={() => void write("text")}>
            {text.exporting.save(text.exporting.format.text)}
          </button>
          {kind === "flags" && (
            <button disabled={busy} onClick={() => void write("csv")}>
              {text.exporting.save(text.exporting.format.csv)}
            </button>
          )}
        </div>
        <div className="note">{text.exporting.pdfHint}</div>
        {result && <div className={result.ok ? "note" : "warn"}>{result.message}</div>}
        <div className="row">
          <span className="grow" />
          <button onClick={onClose}>{text.exporting.close}</button>
        </div>
      </div>
    </div>
  );
}
