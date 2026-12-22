import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import { api, type CaseView, errorText, fileUrl, onCopyProgress, onImport } from "./api";
import { isVideoName, videoExtensions } from "./cameras";
import { CaseList } from "./CaseList";
import { ImportScreen, type Progress } from "./ImportScreen";
import { knownPicture, rememberPicture, showsPicture } from "./picture";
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
  /** The video being checked for a picture, or copied because it has none. */
  const [picture, setPicture] = useState<{ id: string; copying: number | null } | null>(null);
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

  // Once a case is ready, each video is tried out of sight. One that this
  // computer cannot show gets a playback copy.
  const busyWithPicture = picture !== null;
  useEffect(() => {
    if (!ready || !view || busyWithPicture) return;
    const source = view.case.sources.find((s) => {
      const file = view.files[s.id];
      return file?.present && !file.uses_copy && s.sha256 && knownPicture(s.sha256) === null;
    });
    if (!source) return;
    // The case may be closed or changed while this waits. The effect's own
    // clean-up cannot say so: it runs as soon as the check is announced.
    const dir = view.dir;
    const isStale = () => viewRef.current?.dir !== dir;
    setPicture({ id: source.id, copying: null });
    (async () => {
      const result = await showsPicture(fileUrl(view.files[source.id].play_path));
      if (isStale()) return setPicture(null);
      api.note(`picture check: ${source.id}: ${result.ok === null ? "not told" : result.ok ? "ok" : "NO PICTURE"} (${result.detail})`);
      if (result.ok === null) {
        // Tried again when the window is next looked at.
        await new Promise<void>((resolve) => window.addEventListener("focus", () => resolve(), { once: true }));
        return setPicture(null);
      }
      rememberPicture(source.sha256, result.ok);
      if (!result.ok) {
        setPicture({ id: source.id, copying: 0 });
        try {
          const next = await api.makePlaybackCopy(source.id, null);
          if (viewRef.current?.dir === next.dir) setView(next);
        } catch (e) {
          setError(text.picture.failed(source.file_name, `${errorText(e)} (${result.detail})`));
        }
      }
      setPicture(null);
    })();
    // Runs again as each video is dealt with.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready, view, busyWithPicture]);

  useEffect(() => {
    const unlisten = onCopyProgress((p) =>
      setPicture((now) => (now && now.id === p.id && now.copying !== null ? { ...now, copying: p.done } : now)),
    );
    return () => void unlisten.then((stop) => stop());
  }, []);

  /** Places a video by hand and lines the case up again around it. */
  const place = async (id: string, offsetS: number | null) => {
    try {
      const next = await api.setManualOffset(id, offsetS);
      viewRef.current = next;
      setView(next);
      if (next.needs_import) await startImport([]);
    } catch (e) {
      fail(e);
    }
  };

  /** Makes playback copies one after another, showing how far each has got. */
  const makeCopies = async (ids: string[], maxHeight: number | null) => {
    if (picture) return;
    for (const id of ids) {
      const name = viewRef.current?.case.sources.find((s) => s.id === id)?.file_name ?? id;
      setPicture({ id, copying: 0 });
      try {
        const next = await api.makePlaybackCopy(id, maxHeight);
        if (viewRef.current?.dir === next.dir) setView(next);
      } catch (e) {
        setError(text.picture.failed(name, errorText(e)));
        break;
      }
    }
    setPicture(null);
  };

  const pictureSource = picture && view?.case.sources.find((s) => s.id === picture.id);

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
      {pictureSource && picture && (
        <div className="status-bar">
          <span className="grow">
            {picture.copying === null
              ? text.picture.checking(pictureSource.file_name)
              : text.picture.copying(pictureSource.file_name, Math.round(picture.copying * 100))}
          </span>
          {picture.copying !== null && (
            <button onClick={() => api.cancelImport().catch(fail)}>{text.picture.stop}</button>
          )}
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
          onPlace={place}
          onCopies={makeCopies}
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
