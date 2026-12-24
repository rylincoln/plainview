import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState, useSyncExternalStore } from "react";
import { api, fileUrl, onCopyProgress, onDownload, onImport, onSpeech } from "./api";
import { videoExtensions } from "./cameras";
import { CaseList } from "./CaseList";
import { type Backend, CaseStore, isReady } from "./caseStore";
import { ComputerStore } from "./computerStore";
import { ImportScreen } from "./ImportScreen";
import { knownPicture, rememberPicture, showsPicture } from "./picture";
import { SelfTest } from "./SelfTest";
import { errorText, text } from "./text";
import { Viewer } from "./Viewer";

/** Turns a listener that is set up later into one that can be stopped now. */
const stopper = (unlisten: Promise<() => void>) => () => void unlisten.then((stop) => stop());

const backend: Backend = {
  ...api,
  onImport: (handler) => stopper(onImport(handler)),
  onCopyProgress: (handler) => stopper(onCopyProgress(handler)),
  onSpeech: (handler) => stopper(onSpeech(handler)),
  now: () => Date.now(),
  probe: (path) => showsPicture(fileUrl(path)),
  verdict: knownPicture,
  remember: rememberPicture,
  whenInView: () => new Promise((resolve) => window.addEventListener("focus", () => resolve(), { once: true })),
};

const store = new CaseStore(backend);
const computer = new ComputerStore({ ...api, onDownload: (handler) => stopper(onDownload(handler)) }, (message) =>
  store.report(message),
);

export function App() {
  const { view, progress, stopping, error, work, speech } = useSyncExternalStore(store.subscribe, () => store.state);
  const [dropOver, setDropOver] = useState(false);
  const [adding, setAdding] = useState(false);
  /** "only" when the app was started just to run the self-test. */
  const [selfTest, setSelfTest] = useState<"off" | "on" | "only">("off");

  useEffect(() => {
    api.selfTestOnly().then(
      (only) => only && setSelfTest("only"),
      (e) => store.report(errorText(e)),
    );
    const stops = [store.start(), computer.start()];
    return () => stops.forEach((stop) => stop());
  }, []);

  // A screen for adding videos is left once there is something to import.
  const importing = !!view?.importing;
  useEffect(() => {
    if (importing || !view) setAdding(false);
  }, [importing, view]);

  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      const current = store.state.view;
      const accepts = !!current && !current.importing;
      if (event.payload.type === "over" || event.payload.type === "enter") setDropOver(accepts);
      else setDropOver(false);
      if (event.payload.type === "drop" && accepts) void store.addVideos(event.payload.paths);
    });
    return stopper(unlisten);
  }, []);

  const pickVideos = async () => {
    try {
      const paths = await open({
        multiple: true,
        filters: [{ name: text.videoFiles, extensions: [...videoExtensions] }],
      });
      if (paths?.length) await store.addVideos(paths);
    } catch (e) {
      store.report(errorText(e));
    }
  };

  const remove = async (id: string) => {
    const source = view?.case.sources.find((s) => s.id === id);
    if (!source) return;
    try {
      if (await ask(text.importing.removeConfirm(source.file_name))) await store.remove(id);
    } catch (e) {
      store.report(errorText(e));
    }
  };

  const ready = isReady(view) && !adding;
  const workSource = work && view?.case.sources.find((s) => s.id === work.id);

  if (selfTest !== "off") {
    return <SelfTest onClose={selfTest === "only" ? null : () => setSelfTest("off")} />;
  }

  return (
    <>
      {error && (
        <div className="error-bar">
          <span className="grow">{error}</span>
          <button onClick={() => store.dismissError()}>OK</button>
        </div>
      )}
      {workSource && work && (
        <div className="status-bar">
          <span className="grow">
            {work.copying === null
              ? text.picture.checking(workSource.file_name)
              : text.picture.copying(workSource.file_name, Math.round(work.copying * 100))}
          </span>
          {work.copying !== null && <button onClick={() => store.stop()}>{text.picture.stop}</button>}
        </div>
      )}
      {!view ? (
        <CaseList computer={computer} onOpen={(v) => store.adopt(v)} onError={(m) => store.report(m)} onSelfTest={() => setSelfTest("on")} />
      ) : ready ? (
        <Viewer
          view={view}
          store={store}
          computer={computer}
          speech={speech}
          onBack={() => store.close()}
          onAddVideos={() => setAdding(true)}
          onRemove={remove}
        />
      ) : (
        <ImportScreen
          view={view}
          progress={progress}
          stopping={stopping}
          dropOver={dropOver}
          onBack={adding && view.case.sync && !view.importing ? () => setAdding(false) : () => store.close()}
          onAdd={pickVideos}
          onResume={() => void store.resume()}
          onStop={() => store.stop()}
          onRemove={remove}
        />
      )}
    </>
  );
}
