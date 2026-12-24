import { useEffect, useState } from "react";
import type { Aside, Speaker, Weighed } from "./api";
import type { CaseStore } from "./caseStore";
import { text } from "./text";

interface Props {
  store: CaseStore;
  /** The video whose transcript the work was done on. */
  sourceId: string;
  aside: Aside[];
  speakers: Speaker[];
  onClose: () => void;
}

/** A time such as `2026-01-02T03:04:05Z` as this computer writes times. */
function local(when: string): string {
  const date = new Date(when);
  return Number.isNaN(date.getTime()) ? when : date.toLocaleString();
}

/**
 * Corrections and speaker labels that were set aside when a transcript was
 * made again: what of each can go back, shown before anything is changed.
 */
export function SetAsideDialog({ store, sourceId, aside, speakers, onClose }: Props) {
  const [name, setName] = useState(aside[0]?.name ?? "");
  // What the chosen work would do, and once it is put back, what it did.
  const [weighed, setWeighed] = useState<Weighed | null>(null);
  const [done, setDone] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let wanted = true;
    setWeighed(null);
    setDone(false);
    if (name) void store.weighSetAside(sourceId, name).then((w) => wanted && setWeighed(w));
    return () => {
      wanted = false;
    };
  }, [store, sourceId, name]);

  const putBack = async () => {
    setBusy(true);
    const result = await store.putBack(sourceId, name);
    setBusy(false);
    if (result) {
      setWeighed(result);
      setDone(true);
    }
  };
  const nameOf = (id: string | null) => speakers.find((s) => s.id === id)?.name;

  return (
    <div className="overlay" onClick={onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2>{text.setAside.title}</h2>
        <div className="note">{text.setAside.intro}</div>
        {aside.length > 1 && !done && (
          <select value={name} disabled={busy} onChange={(e) => setName(e.target.value)}>
            {aside.map((a) => (
              <option key={a.name} value={a.name}>
                {text.setAside.entry(local(a.when), a.lines)}
              </option>
            ))}
          </select>
        )}
        {aside.length === 1 && !done && <div>{text.setAside.entry(local(aside[0].when), aside[0].lines)}</div>}
        {weighed && (
          <>
            <strong>
              {done
                ? text.setAside.done(weighed.fits)
                : text.setAside.fits(weighed.fits, weighed.fits + weighed.left.length, weighed.shaped)}
            </strong>
            {weighed.unchecked > 0 && <div className="note">{text.setAside.unchecked(weighed.unchecked)}</div>}
            {weighed.replaces && weighed.fits + weighed.shaped > 0 && (
              <div className="note">{done ? text.setAside.replaced : text.setAside.replaces}</div>
            )}
            {weighed.left.length > 0 && (
              <>
                <div className="note">{text.setAside.left}</div>
                <div className="left-lines selectable">
                  {weighed.left.map((line, i) => (
                    <div key={i} className="left-line">
                      <div>
                        {nameOf(line.speaker) && <strong>{nameOf(line.speaker)}: </strong>}
                        {line.text ?? text.setAside.labelOnly}
                      </div>
                      {line.heard !== null && <div className="note">{text.speech.heard(line.heard)}</div>}
                    </div>
                  ))}
                </div>
              </>
            )}
          </>
        )}
        <div className="row">
          <span className="grow" />
          {!done && (
            <button className="primary" disabled={busy || !weighed || weighed.fits + weighed.shaped === 0} onClick={() => void putBack()}>
              {text.setAside.putBack}
            </button>
          )}
          <button onClick={onClose}>{text.setAside.close}</button>
        </div>
      </div>
    </div>
  );
}
