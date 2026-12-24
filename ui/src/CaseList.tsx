import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type CaseView, errorText, type Recent, type Settings, type Update } from "./api";
import { text } from "./text";

interface Props {
  onOpen: (view: CaseView) => void;
  onError: (message: string) => void;
  onSelfTest?: () => void;
}

const pickFolder = async () => {
  const dir = await open({ directory: true });
  return typeof dir === "string" ? dir : null;
};

/** What asking about a new version answered: asked once each time the app
 * runs, not each time this list is shown. */
let asked: Promise<Update | null> | null = null;

export function CaseList({ onOpen, onError, onSelfTest }: Props) {
  const [recent, setRecent] = useState<Recent[]>([]);
  const [creating, setCreating] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  /** Whether the question about checking for new versions is still open. */
  const [asking, setAsking] = useState(false);
  const [update, setUpdate] = useState<Update | null>(null);

  useEffect(() => {
    api.recentCases().then(setRecent, (e) => onError(errorText(e)));
  }, [onError]);

  // A check that fails says nothing: being offline is not worth a message.
  const look = () => {
    asked ??= api.checkUpdate().catch(() => null);
    return asked.then(setUpdate);
  };
  useEffect(() => {
    api.settings().then(
      (settings) => {
        setAsking(settings.check_updates === null);
        if (settings.check_updates) void look();
      },
      () => {},
    );
  }, []);
  const answer = (allowed: boolean) =>
    api.setCheckUpdates(allowed).then(
      () => {
        setAsking(false);
        if (allowed) void look();
      },
      (e) => onError(errorText(e)),
    );

  const run = (work: () => Promise<void>) => work().catch((e) => onError(errorText(e)));

  return (
    <div className="page">
      <div className="row">
        <h1 className="grow">{text.cases.title}</h1>
        <button onClick={() => setSettingsOpen(true)}>{text.settings.title}</button>
      </div>
      <p className="muted">{text.cases.intro}</p>
      {asking && (
        <div className="card">
          <strong>{text.updates.question}</strong>
          <div className="note">{text.updates.detail}</div>
          <div className="row">
            <button onClick={() => void answer(true)}>{text.updates.yes}</button>
            <button onClick={() => void answer(false)}>{text.updates.no}</button>
          </div>
        </div>
      )}
      {update && (
        <div className="card">
          <div className="row">
            <strong className="grow">{text.updates.available(update.version, update.test)}</strong>
            <button
              onClick={() => {
                asked = Promise.resolve(null);
                setUpdate(null);
              }}
            >
              {text.updates.dismiss}
            </button>
          </div>
          <div className="note path selectable">{update.url}</div>
        </div>
      )}
      <div className="row">
        <button className="primary" onClick={() => setCreating(true)}>
          {text.cases.newCase}
        </button>
        <button
          onClick={() =>
            run(async () => {
              const dir = await pickFolder();
              if (dir) onOpen(await api.openCase(dir));
            })
          }
        >
          {text.cases.openOther}
        </button>
      </div>
      {creating && <NewCase onOpen={onOpen} onError={onError} onClose={() => setCreating(false)} />}
      {recent.length === 0 && <p className="muted">{text.cases.none}</p>}
      {recent.map((r) => (
        <div
          key={r.dir}
          className={`card${r.present ? " clickable" : ""}`}
          onClick={() => r.present && run(async () => onOpen(await api.openCase(r.dir)))}
        >
          <div className="row">
            <strong className="grow">{r.name}</strong>
            <span className="note">
              {text.cases.lastOpened(new Date(r.opened_unix * 1000).toLocaleDateString())}
            </span>
          </div>
          <div className="note path">{r.dir}</div>
          {!r.present && (
            <div className="row">
              <span className="warn">{text.cases.missing}</span>
              <button
                className="link"
                onClick={(e) => {
                  e.stopPropagation();
                  run(async () => setRecent(await api.forgetRecent(r.dir)));
                }}
              >
                {text.cases.forget}
              </button>
            </div>
          )}
        </div>
      ))}
      <p>
        <button className="link" onClick={onSelfTest}>
          {text.selfTest.open}
        </button>
      </p>
      {settingsOpen && <SettingsDialog onError={onError} onClose={() => setSettingsOpen(false)} />}
    </div>
  );
}

function NewCase({ onOpen, onError, onClose }: Props & { onClose: () => void }) {
  const [name, setName] = useState("");
  const [parent, setParent] = useState<string | null>(null);
  return (
    <div className="card form">
      <label>
        {text.cases.name}
        <input
          type="text"
          autoFocus
          value={name}
          placeholder={text.cases.namePlaceholder}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <div>
        {text.cases.place}
        <div className="row">
          <span className="note path grow">{parent ?? "—"}</span>
          <button onClick={() => pickFolder().then((dir) => void (dir && setParent(dir)), (e) => onError(errorText(e)))}>
            {text.cases.choosePlace}
          </button>
        </div>
        <div className="note">{text.cases.placeHint}</div>
      </div>
      <div className="row">
        <button
          className="primary"
          disabled={!name.trim() || !parent}
          onClick={() => parent && api.createCase(parent, name).then(onOpen, (e) => onError(errorText(e)))}
        >
          {text.cases.create}
        </button>
        <button onClick={onClose}>{text.cases.cancel}</button>
      </div>
    </div>
  );
}

function SettingsDialog({ onError, onClose }: { onError: (m: string) => void; onClose: () => void }) {
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    api.settings().then(setSettings, (e) => onError(errorText(e)));
  }, [onError]);
  const set = (dir: string | null) => api.setFfmpegDir(dir).then(setSettings, (e) => onError(errorText(e)));
  const allow = (allowed: boolean) =>
    api.setCheckUpdates(allowed).then(setSettings, (e) => onError(errorText(e)));
  return (
    <div className="overlay" onClick={onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2>{text.settings.title}</h2>
        <div>
          {text.settings.ffmpeg}
          <div className="row">
            <span className="note path grow">{settings?.ffmpeg_dir ?? "—"}</span>
            <button onClick={() => pickFolder().then((dir) => void (dir && set(dir)), (e) => onError(errorText(e)))}>
              {text.settings.choose}
            </button>
            <button disabled={!settings?.ffmpeg_dir} onClick={() => set(null)}>
              {text.settings.clear}
            </button>
          </div>
          <div className="note">{text.settings.ffmpegHint}</div>
        </div>
        <label className="row">
          <input
            type="checkbox"
            checked={settings?.check_updates === true}
            disabled={!settings}
            onChange={(e) => void allow(e.currentTarget.checked)}
          />
          {text.settings.updates}
        </label>
        <div className="note">{text.updates.detail}</div>
        <div className="row">
          <span className="grow" />
          <button onClick={onClose}>{text.settings.close}</button>
        </div>
      </div>
    </div>
  );
}
