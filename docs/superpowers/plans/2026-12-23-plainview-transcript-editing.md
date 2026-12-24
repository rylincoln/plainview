# Plan 4: transcript correction and speaker labels

Goal: the reviewer can correct the text of any transcript line, label lines by speaker, split a line at a word and merge it with the next. The machine's transcript stays untouched underneath, every reviewed line can be traced back to the machine's words, and a corrected line can be restored. No flags or exports (plan 5); no installers (plan 6).

Spec: `docs/superpowers/specs/2026-12-22-footage-review-desktop-app-design.md`, sections "Transcript editing", "Cases" and "Adding and removing videos".

## Constraints that bind every task

- Synthetic data only in the repo, tests and commit messages.
- No network. No new dependency is needed.
- The machine transcript (`transcripts/machine/<id>.json`) is never written by this stage.
- Every write to the case folder is made under the session's `Claim`.
- All user-facing strings in `ui/src/text.ts`; components change the case only through `caseStore.ts`.
- The transcript view says that the text is machine-made and marks which lines a person corrected (spec, anti-goals).
- pnpm only; conventional commits; no attribution lines.

## Layout

- `crates/core/src/review.rs` (new): the reviewer's version of one track's transcript, the lines the viewer shows, and every edit. Tests in `crates/core/tests/review.rs`.
- `crates/core/src/case.rs`: the speaker list in `case.json`.
- `crates/core/src/transcript.rs`: `tracked` prefers the source that has reviewed work; `written_with_spaces` moves here from the speech crate.
- `crates/app/src/session.rs`, `commands.rs`: thin commands over the above.
- `ui/src/caseStore.ts`: holds lines (not machine transcripts) and makes the edits. `ui/src/transcript.ts`: places lines on the timeline, selection. `ui/src/TranscriptPanel.tsx`: editing. `ui/src/SpeakersDialog.tsx` (new).

## What is stored

`transcripts/reviewed/<source-id>.json`, beside the machine's file, written atomically and versioned the same way:

```rust
pub struct Reviewed {
    pub schema_version: u32,   // 1
    pub source_id: String,
    /// What the machine transcript was when this was made on top of it.
    pub sha256: String,
    pub model: String,
    pub language: String,
    /// Only the lines the reviewer has touched, in order, none overlapping.
    pub lines: Vec<Kept>,
}
pub struct Kept {
    /// The machine's words this line is made of: the first, and one past
    /// the last, counting every word of the transcript from 0.
    pub first: usize,
    pub end: usize,
    /// The reviewer's text; absent while the machine's stands.
    pub text: Option<String>,
    /// A speaker's id from `case.json`.
    pub speaker: Option<String>,
}
```

Machine segments that no kept line covers show as they are, so lines still appear as transcription goes on and an untouched transcript has no reviewed file at all. Words are counted across the whole transcript because pieces are only ever added at the end, which leaves earlier counts unchanged.

`case.json` gains `speakers: Vec<Speaker { id, name }>` (left out when empty; ids `s1`, `s2`… never reused within a case).

## What the viewer is given

```rust
pub struct Line {
    pub first: usize, pub end: usize,
    pub start_s: f64, pub end_s: f64,   // from the first and last word
    pub text: String,                   // what to show
    pub machine_text: String,           // what the machine heard for these words
    pub edited: bool,                   // the text is the reviewer's
    pub speaker: Option<String>,        // an id that is still in the case
    pub low: bool,
}
pub fn lines(machine: &Transcript, reviewed: Option<&Reviewed>, speakers: &[Speaker]) -> Vec<Line>
```

- `machine_text` is the segment's own text when the line is exactly one segment, otherwise its words joined (with a space in languages written with spaces).
- `low`: some segment the line draws on has a confidence under 0.6 and the line is not edited. The threshold moves from the front end into the core.

## Edits (all in `review.rs`, each loads, changes, validates and saves)

```rust
pub fn set_text(dir, id, first: usize, text: Option<&str>) -> Result<Vec<Line>>
pub fn set_speaker(dir, id, firsts: &[usize], speaker: Option<&str>) -> Result<Vec<Line>>
pub fn split(dir, id, first: usize, before: usize) -> Result<Vec<Line>>
pub fn merge(dir, id, first: usize) -> Result<Vec<Line>>
pub fn lines_of(dir, id) -> Result<Vec<Line>>
pub fn forget(dir, id) -> Result<()>
```

- A line is named by its `first` word. A `first` that begins no current line is an error, not a guess.
- **`set_text`**: text is trimmed; empty text or text equal to the machine's means "as the machine had it" (`None`). A kept line with no text and no speaker that is exactly one machine segment is dropped from the file.
- **`split`**: `before` counts the words of the text as shown (split on white space); the new line begins with word `before`. Unedited: the machine word `first + before`. Edited, with n shown words over m machine words: the machine word `first + clamp(round(before * m / n), 1, m - 1)`, and each half keeps its share of the reviewer's text. Errors: `before` of 0 or past the last word; a line of one machine word. Both halves keep the speaker.
- **`merge`**: with the next line. Text: unedited if both are, otherwise the two shown texts joined with a space. Speaker: the first line's. An error on the last line.
- **`set_speaker`**: an unknown speaker id is an error. `None` clears.
- **`forget`** replaces `Transcript::remove` at its four call sites: removes the machine transcript and, if there is reviewed work, renames it to `transcripts/reviewed/<id>.<UTC time>.set-aside.json`. The app never deletes a reviewer's work.
- **A machine transcript that has been remade** (other fingerprint, model or language than the reviewed file records): the reviewed file is set aside in the same way the next time it is read, and the lines are the machine's.
- **Tracks that become one** (spec): `tracked` picks the source with reviewed work, then one with a transcript, then the lead.
- Removing a speaker leaves its lines unlabelled (`lines` drops ids no longer in the case); nothing else is rewritten.

## Tasks, in order

1. **Speakers in the case.** `Case::add_speaker(name) -> Result<String>`, `rename_speaker(id, name)`, `remove_speaker(id) -> bool`. Names are trimmed, must not be empty, and no two may be the same ignoring case. Tests in `crates/core/tests/case.rs`: ids are not reused after a removal; a case file without `speakers` opens; duplicates and empty names refused.
2. **Reviewed file and `lines`.** Storage with the checks of `Transcript::open`; `lines` over an untouched, a partly kept and a fully kept transcript. Tests: round trip; a file whose lines overlap, run past the last word, or leave part of a segment uncovered is refused as `BadCase`; lines are in time order and cover every word exactly once.
3. **Edits.** The six functions above. Tests, one per rule listed under "Edits", plus: split then merge gives back the machine's line and an empty file is removed; a piece added to the machine transcript after an edit leaves the edit in place; an edit on a transcript that is still growing.
4. **Staying true when things change.** `forget` at the four call sites; set-aside on a remade transcript; `tracked` prefers reviewed work. Tests in `crates/core/tests/review.rs` and `pipeline.rs`: removing a video sets its reviewed file aside; a changed source does the same; of two sources that become one track the one with corrections is transcribed-for.
5. **Session and commands.** `lines(id)`, `edit_line(id, first, text)`, `label_lines(id, firsts, speaker)`, `split_line(id, first, before)`, `merge_line(id, first)` returning `Vec<Line>`; `add_speaker(name)`, `rename_speaker(id, name)`, `remove_speaker(id)` returning `CaseView`. All under the claim. The `transcript` command goes (the window no longer reads machine files). Tests in `crates/app/tests/session.rs`: an edit while an import holds the claim is refused with the usual message; an edit made while transcription runs survives the next piece.
6. **Front end: store and pure logic.** `Backend` gains the eight commands and `lines`; `CaseState.transcripts` becomes `lines: Record<string, Line[]>`; store methods `editLine`, `labelLines`, `splitLine`, `mergeLine`, `addSpeaker`, `renameSpeaker`, `removeSpeaker`. `transcript.ts`: `placed(lines, cam)` puts lines on the timeline; `shownWords(text)`; `picked(anchor, to, lines)` for a shift-click range. Tests for each, and that a failed edit leaves the lines as they were and reports the error.
7. **Front end: editing in the panel.**
   - Click a line: jump there and pick it. Shift-click: pick the range. Picked lines show a bar: speaker chooser (applies to all picked), and for one picked line Correct, Split, Join with next, and, on a corrected line, the machine's text with Put back.
   - Correct: the line becomes a text box; Enter saves, Escape leaves it.
   - Split: the line's words become buttons; pressing one starts the new line there.
   - Each line shows its speaker's name; corrected lines carry a mark; unsure lines stay marked until corrected.
   - A standing note under the title: the text was made by a machine, and marked lines were corrected by hand.
   - `SpeakersDialog.tsx`: add, rename, remove (removal asks first when the speaker is in use on the shown track).
   - "Transcribe this video again" says, when there are corrections, that they will be set aside.
   - Search looks in the shown text.
8. **Docs.** `CLAUDE.md` (stage status, the reviewed file, `review.rs`), `README.md` (what the reviewer can now do), this plan's amendments.

Work on a `transcript-editing` branch, a commit per task, merged when the checks pass on Linux and Windows in CI and on macOS here.

## What a review of this work should look hardest at

Each has a test in the task named.

1. An edit arrives while transcription is saving a piece: neither is lost (task 5).
2. A hand-edited reviewed file that is inconsistent is refused and left on disk, not "repaired" by overwriting (task 2).
3. Split on an edited line whose text has more or fewer words than the machine's, down to one shown word over many machine words (task 3).
4. A remade or removed machine transcript never leaves corrections pointing at other words (task 4).
5. A removed speaker, and a speaker id typed into the file that the case does not have (tasks 1, 3).

## Known limits, by decision

- Labels are per track; the same speech on another track is labelled separately (spec).
- A set-aside file is kept but the app offers no way to bring it back. (Since changed: the transcript panel offers to put set-aside work back, line by line where the machine's words still stand; see `review::put_back`.)
- No undo beyond Put back, and split and join being each other's reverse.

## Amendments made during execution

These override the text above.

- **`Line` carries `words`**, the words of the text as shown, so that the window offers exactly the places `split` accepts.
- **A joined line takes the second line's speaker when the first has none**, so that joining never drops a label.
- **Work is set aside when its transcript is begun again**, in `transcript::keep`, and when it is forgotten. A reviewed file found to be on top of another transcript is passed over when read and set aside at the next edit: reading never renames anything, because reading does not hold the claim.
- **An edit waits up to a second for transcription to finish saving a piece** before it reports that the case is busy. An import still refuses it at once.
- **The case file counts the speakers ever added** (`speakers_made`), which is what keeps an id from being given out twice.
- **"Transcribe again" is a button in the panel** for a finished track. Stage 3 had the command and its wording but nothing to press.
- **The session keeps no `transcript` command**: the window reads lines only.

### Checked

- macOS: `cargo test --workspace`, clippy and the front end's typecheck, tests and build.
- Linux and Windows: the same in CI.

### Not yet checked

- Nothing of this stage has been looked at on screen: picking lines, the correction box, the word buttons for a split, the speakers dialog.
- The moment an edit meets transcription saving a piece is covered only by the claim and by a test of an edit on a growing transcript, not by a test that makes the two collide.
