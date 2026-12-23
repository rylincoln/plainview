import { ask } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import type { Speaker } from "./api";
import type { CaseStore } from "./caseStore";
import { text } from "./text";

interface Props {
  store: CaseStore;
  speakers: Speaker[];
  onClose: () => void;
}

/** The people heard in the case: naming them, renaming them, taking them off. */
export function SpeakersDialog({ store, speakers, onClose }: Props) {
  const [name, setName] = useState("");

  const add = async () => {
    if (name.trim() && (await store.addSpeaker(name))) setName("");
  };
  const rename = async (speaker: Speaker, input: HTMLInputElement) => {
    const wanted = input.value.trim();
    if (wanted === speaker.name) return;
    // A name that is refused, or none at all, leaves the old one showing.
    if (!wanted || !(await store.renameSpeaker(speaker.id, wanted))) input.value = speaker.name;
  };
  const remove = async (speaker: Speaker) => {
    const used = Object.values(store.state.lines).some((lines) => lines.some((l) => l.speaker === speaker.id));
    if (!used || (await ask(text.speakers.removeConfirm(speaker.name)))) await store.removeSpeaker(speaker.id);
  };

  return (
    <div className="overlay" onClick={onClose}>
      <div className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2>{text.speakers.title}</h2>
        <div className="note">{text.speakers.intro}</div>
        {speakers.length === 0 && <div className="note">{text.speakers.none}</div>}
        {speakers.map((speaker) => (
          <div className="row speaker-row" key={`${speaker.id}:${speaker.name}`}>
            <input
              type="text"
              defaultValue={speaker.name}
              aria-label={text.speakers.name}
              onBlur={(e) => void rename(speaker, e.currentTarget)}
              onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            />
            <button onClick={() => void remove(speaker)}>{text.speakers.remove}</button>
          </div>
        ))}
        <div className="row speaker-row">
          <input
            type="text"
            placeholder={text.speakers.name}
            value={name}
            autoFocus
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void add()}
          />
          <button className="primary" disabled={!name.trim()} onClick={() => void add()}>
            {text.speakers.add}
          </button>
        </div>
        <div className="row">
          <span className="grow" />
          <button onClick={onClose}>{text.speakers.close}</button>
        </div>
      </div>
    </div>
  );
}
