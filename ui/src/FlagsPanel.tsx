import type { QuoteNow } from "./api";
import type { CaseStore } from "./caseStore";
import type { PlacedFlag } from "./flags";
import type { Player } from "./player";
import { text } from "./text";
import { hms } from "./timeline";

interface Props {
  flags: PlacedFlag[];
  quotes: Record<string, QuoteNow>;
  player: Player;
  store: CaseStore;
  /** The flag just made, whose note is ready to be typed. */
  fresh: string | null;
  onFlagNow: () => void;
}

/** The moments the reviewer has marked, each with their note. */
export function FlagsPanel({ flags, quotes, player, store, fresh, onFlagNow }: Props) {
  return (
    <>
      <div className="row">
        <h2 className="grow">{text.flags.title}</h2>
        <button onClick={onFlagNow} title={text.flags.nowHint}>
          {text.flags.now}
        </button>
      </div>
      {flags.length === 0 && <div className="note">{text.flags.none}</div>}
      {flags.map(({ flag, T }) => {
        const quote = quotes[flag.id] ?? (flag.quote && { text: flag.quote.text, corrected: false });
        return (
          <div className="cam flag" key={flag.id}>
            <div className="row">
              {T === null ? (
                <span className="warn grow">{text.flags.gone}</span>
              ) : (
                <button className="link grow" onClick={() => player.seek(T)} title={text.flags.jump}>
                  {hms(T)}
                </button>
              )}
              <button onClick={() => void store.unflag(flag.id)}>{text.flags.remove}</button>
            </div>
            <textarea
              rows={2}
              defaultValue={flag.note}
              placeholder={text.flags.note}
              autoFocus={flag.id === fresh}
              onBlur={(e) => {
                if (e.currentTarget.value.trim() !== flag.note) void store.noteFlag(flag.id, e.currentTarget.value);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey) {
                  e.preventDefault();
                  e.currentTarget.blur();
                }
              }}
            />
            {quote && (
              <div className="note quote">
                “{quote.text}”{quote.corrected && <span className="mark">{text.speech.corrected}</span>}
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}
