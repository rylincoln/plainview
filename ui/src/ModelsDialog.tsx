import { useEffect, useState } from "react";
import { api, type ModelView, onDownload } from "./api";
import type { CaseStore } from "./caseStore";
import { errorText, text } from "./text";

/** Languages offered by name; the model knows many more and finds them itself. */
const LANGUAGES: [string, string][] = [
  ["en", "English"],
  ["es", "Español"],
  ["fr", "Français"],
  ["pt", "Português"],
  ["de", "Deutsch"],
  ["it", "Italiano"],
  ["pl", "Polski"],
  ["ru", "Русский"],
  ["uk", "Українська"],
  ["ar", "العربية"],
  ["hi", "हिन्दी"],
  ["vi", "Tiếng Việt"],
  ["tl", "Tagalog"],
  ["zh", "中文"],
  ["ja", "日本語"],
  ["ko", "한국어"],
];

interface Props {
  store: CaseStore;
  language: string | null;
  onClose: () => void;
}

/** Choosing a speech model, fetching it if need be, and starting the work. */
export function ModelsDialog({ store, language, onClose }: Props) {
  const [models, setModels] = useState<ModelView[]>([]);
  const [fetching, setFetching] = useState<{ id: string; bytes: number } | null>(null);
  const fail = (e: unknown) => store.report(errorText(e));

  useEffect(() => {
    api.models().then(setModels, fail);
    const unlisten = onDownload((p) => setFetching((now) => (now && now.id === p.id ? p : now)));
    return () => void unlisten.then((stop) => stop());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const download = async (id: string) => {
    setFetching({ id, bytes: 0 });
    try {
      setModels(await api.downloadModel(id));
    } catch (e) {
      fail(e);
    }
    setFetching(null);
  };

  const use = async (id: string) => {
    try {
      await api.setModel(id);
      await store.transcribe(id);
      onClose();
    } catch (e) {
      fail(e);
    }
  };

  return (
    <div className="overlay" onClick={onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2>{text.models.title}</h2>
        <div className="note">{text.models.intro}</div>
        {models.map((m) => {
          const size = text.models.size(m.size_bytes);
          const mine = fetching?.id === m.id ? fetching : null;
          return (
            <div className="cam" key={m.id}>
              <div className="row">
                <strong className="grow">{m.id === "best" ? text.models.best : text.models.fast}</strong>
                {m.recommended && <span className="note">{text.models.recommended}</span>}
              </div>
              <div className="note">{m.id === "best" ? text.models.bestHint : text.models.fastHint}</div>
              {mine ? (
                <>
                  <div className="progress">
                    <div style={{ width: `${(mine.bytes / m.size_bytes) * 100}%` }} />
                  </div>
                  <div className="row">
                    <span className="note grow">
                      {text.models.downloading(Math.floor((mine.bytes / m.size_bytes) * 100))}
                    </span>
                    <button onClick={() => api.cancelDownload().catch(fail)}>{text.models.cancel}</button>
                  </div>
                </>
              ) : m.present ? (
                <div className="row">
                  <span className="note grow">
                    {text.models.here} · {size}
                  </span>
                  <button className="primary" onClick={() => void use(m.id)}>
                    {text.models.use}
                  </button>
                </div>
              ) : (
                <div className="row">
                  <span className="grow" />
                  <button disabled={!!fetching} onClick={() => void download(m.id)}>
                    {text.models.download(size)}
                  </button>
                </div>
              )}
            </div>
          );
        })}
        <label className="form">
          {text.models.language}
          <select value={language ?? ""} onChange={(e) => void store.setLanguage(e.target.value || null)}>
            <option value="">{text.models.auto}</option>
            {LANGUAGES.map(([code, name]) => (
              <option key={code} value={code}>
                {name}
              </option>
            ))}
          </select>
          <span className="note">{text.models.languageHint}</span>
        </label>
        <div className="row">
          <span className="grow" />
          <button onClick={onClose}>{text.models.close}</button>
        </div>
      </div>
    </div>
  );
}
