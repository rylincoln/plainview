import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type CaseView, errorText, onImport } from "./api";
import { isVideoName, videoExtensions } from "./cameras";
import { CaseList } from "./CaseList";
import { ImportScreen, type Progress } from "./ImportScreen";
import { SelfTest } from "./SelfTest";
import { text } from "./text";
import { Viewer } from "./Viewer";

export function App() {
  const [view, setView] = useState<CaseView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [stopping, setStopping] = useState(false);
  const [dropOver, setDropOver] = useState(false);
  const [adding, setAdding] = useState(false);
  /** "only" when the app was started just to run the self-test. */
  const [selfTest, setSelfTest] = useState<"off" | "on" | "only">("off");
  const viewRef = useRef(view);
  viewRef.current = view;

  const fail = useCallback((e: unknown) => setError(errorText(e)), []);

  /** Starts an import of `paths`, or carries one on if there are none. */
  const startImport = useCallback(
    async (paths: string[]) => {
      const current = viewRef.current;
      if (!current || current.importing) return;
      try {
        setProgress(null);
        setStopping(false);
        await (paths.length ? api.addVideos(paths) : api.resumeImport());
        setView({ ...current, importing: true });
        setAdding(false);
      } catch (e) {
        fail(e);
      }
    },
    [fail],
  );

  const addPaths = useCallback(
    (paths: string[]) => {
      const videos = paths.filter(isVideoName);
      if (videos.length < paths.length) setError(text.importing.dropped(paths.length - videos.length));
      if (videos.length) void startImport(videos);
    },
    [startImport],
  );

  useEffect(() => {
    api.currentCase().then(setView, fail);
    api.selfTestOnly().then((only) => only && setSelfTest("only"), fail);
    const unlisten = onImport((event) => {
      if (event.kind === "progress") {
        setProgress(event);
        return;
      }
      setProgress(null);
      setStopping(false);
      if (event.view) setView(event.view);
      if (event.kind === "failed") setError(`${text.importing.failed}: ${event.message}`);
    });
    return () => void unlisten.then((stop) => stop());
  }, [fail]);

  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      const current = viewRef.current;
      const accepts = !!current && !current.importing;
      if (event.payload.type === "over" || event.payload.type === "enter") setDropOver(accepts);
      else setDropOver(false);
      if (event.payload.type === "drop" && accepts) addPaths(event.payload.paths);
    });
    return () => void unlisten.then((stop) => stop());
  }, [addPaths]);

  const pickVideos = async () => {
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: text.videoFiles, extensions: [...videoExtensions] }],
      });
      if (paths?.length) addPaths(paths);
    } catch (e) {
      fail(e);
    }
  };

  const remove = async (id: string) => {
    const source = view?.case.sources.find((s) => s.id === id);
    if (!source) return;
    try {
      if (!(await ask(text.importing.removeConfirm(source.file_name)))) return;
      const next = await api.removeVideo(id);
      viewRef.current = next;
      setView(next);
      // What is left is lined up again straight away.
      if (next.needs_import) await startImport([]);
    } catch (e) {
      fail(e);
    }
  };

  const back = () => {
    api.closeCase().catch(fail);
    setView(null);
    setAdding(false);
  };

  const ready = view && view.case.sync && !view.importing && !view.needs_import && !adding;

  if (selfTest !== "off") {
    return <SelfTest onClose={selfTest === "only" ? null : () => setSelfTest("off")} />;
  }

  return (
    <>
      {error && (
        <div className="error-bar">
          <span className="grow">{error}</span>
          <button onClick={() => setError(null)}>OK</button>
        </div>
      )}
      {!view ? (
        <CaseList onOpen={setView} onError={setError} onSelfTest={() => setSelfTest("on")} />
      ) : ready ? (
        <Viewer
          view={view}
          onView={setView}
          onError={setError}
          onBack={back}
          onAddVideos={() => setAdding(true)}
          onRemove={remove}
        />
      ) : (
        <ImportScreen
          view={view}
          progress={progress}
          stopping={stopping}
          dropOver={dropOver}
          onBack={adding && view.case.sync && !view.importing ? () => setAdding(false) : back}
          onAdd={pickVideos}
          onResume={() => void startImport([])}
          onStop={() => {
            setStopping(true);
            api.cancelImport().catch(fail);
          }}
          onRemove={remove}
        />
      )}
    </>
  );
}
