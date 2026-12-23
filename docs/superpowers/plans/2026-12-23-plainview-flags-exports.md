# Plan 5: flags and exports

Goal: the reviewer can flag moments with a note, see them listed and marked on the timeline, and export transcripts and the flag list as files that say exactly which original recording, and where in it, each line and flag refers to. No installers or update check (plan 6).

Spec: `docs/superpowers/specs/2026-12-22-footage-review-desktop-app-design.md`, sections "Flags", "Exports", "Adding and removing videos" and the anti-goals.

## Constraints that bind every task

- Synthetic data only in the repo, tests and commit messages.
- No network and no extra software: every export is made by the core itself.
- A flag is stored against a position in one original file, never against the timeline (spec), so it holds when videos are added or the timeline's zero moves.
- Every export carries: the file names and SHA-256 fingerprints of the originals, the app version, the speech model, the date, a statement that the transcript is machine-made, and a mark on lines a person corrected.
- The app never characterises what happened: exports hold times, the transcript and the reviewer's own words, nothing else.
- An export is never written over a source video or into the case's own files.
- The product name stays out of the code: the app passes its name and version in.
- Case changes under the `Claim`; strings in `ui/src/text.ts`; changes through `caseStore.ts`; pnpm; conventional commits; no attribution lines.

## Layout

- `crates/core/src/case.rs`: `Flag`, `Quote`, and the flag list in `case.json`.
- `crates/core/src/review.rs`: making a quote from a line and reading it back as the line now stands.
- `crates/core/src/export.rs` (new): what each export says, as rows of text. `crates/core/src/pdf.rs` (new): rows of text as a PDF.
- `crates/app/src/session.rs`, `commands.rs`: flag commands and `export`.
- `ui/src/flags.ts` (pure), `ui/src/FlagsPanel.tsx`, `ui/src/ExportDialog.tsx`; marks on the timeline strip in `Viewer.tsx`.

## Flags

```rust
pub struct Flag {
    pub id: String,            // f1, f2 ...; never given out twice (flags_made)
    pub source_id: String,     // the original it is a position in
    pub local_s: f64,          // seconds into that file
    pub note: String,          // the reviewer's words; may be empty
    pub quote: Option<Quote>,
    pub created: String,       // RFC 3339 UTC
}
pub struct Quote {
    pub source_id: String,     // whose transcript
    pub first: usize, pub end: usize,   // the machine's words
    pub heard: String,         // those words as the machine has them, when flagged
    pub text: String,          // the line as it was shown, when flagged
}
```

- `Case::add_flag(source_id, local_s, note, quote) -> Result<String>`, `set_flag_note(id, note)`, `remove_flag(id) -> bool`. `local_s` must be finite and within the source's length.
- **A quote follows later corrections.** `review::quote_of(dir, source_id, first) -> Result<Quote>` makes one from a current line. `review::quoted(dir, &Quote) -> Result<String>` gives the text to show: if the machine's words `first..end` still read as `heard`, the current text of the lines that cover them; otherwise (the transcript was made again or is gone) the text kept when it was flagged. So a line corrected after it was flagged is quoted as corrected, and a remade transcript never puts other words in a flag.
- **A removed video keeps its flags.** They stay in the case, are listed as having no video, and cannot be jumped to. Adding the same file again brings them back.
- Timeline time of a flag: `local_s / rate + offset_s` of its source's placement.

## Exports

```rust
pub struct Stamp { pub app: String, pub at: String }   // "<name> <version>", RFC 3339 UTC
pub enum What { Transcript { source_id: String }, AllTranscripts, Flags }
pub enum Format { Text, Pdf, Csv }
pub fn export(case_dir: &Path, what: &What, format: Format, to: &Path, stamp: &Stamp) -> Result<()>
pub fn document(case_dir: &Path, what: &What, stamp: &Stamp) -> Result<Vec<Row>>   // Row { text, bold }
```

- **One layout for text and PDF.** `document` makes rows of at most 84 characters, wrapped at spaces with a hanging indent. The text file is those rows; the PDF is the same rows in a fixed-width face, 54 to a page, with "Page n of m" at the foot. A fixed width is what lets the core lay pages out with no font files and no dependency.
- **PDF covers Western European writing only** (the characters of Windows-1252). Asked for a PDF of anything else, `export` refuses with a message naming the first character it cannot show and pointing to the text file, which is UTF-8 and shows everything. It never substitutes or drops a character.
- **Head of every export:** case name; each original's file name, SHA-256 and length; speech model and language of each transcript used; `stamp`; and, for transcripts, this statement: "This transcript was made by a speech-recognition model. It can contain errors and nobody has certified it. Lines marked * were corrected by a person. Lines marked ? are ones the model was unsure of. Check anything that matters against the recording."
- **Transcript of one video:** each line as `H:MM:SS` into that video's own file, the mark, `SPEAKER:` if labelled, the text. If the wall clock is set, the clock time too. For a video that shares another's recording, times are converted to its own file through the timeline, lines outside it are left out, and the head says whose audio was transcribed. A video with no transcript yet is refused; one still being transcribed says so in the head.
- **All cameras:** every track's lines in timeline order, each with timeline time, clock time if set, the file it was heard on and the position in that file.
- **Flag list (PDF, text or CSV):** in timeline order: number, timeline time, clock time if set, the note, the quote with its mark, and for every video recording at that moment its file name and position. Flags whose video is gone are listed last, as such. CSV: the head as rows whose first cell starts with `#`, a header row, one row per flag, a `position in <file>` column per video; cells quoted by RFC 4180.
- **Where it may be written:** not onto a source video, not inside the case folder. Written through a `.part` file and renamed.
- Page size: US Letter.

## Tasks, in order

1. **Flags in the case.** Types, the three methods, validation on open (ids as for speakers; quote ranges not empty). Tests in `tests/case.rs`: round trip; ids not reused; a position past the end or not finite refused; a removed source keeps its flags.
2. **Quotes.** `quote_of`, `quoted`. Tests in `tests/review.rs`: a quote follows a correction made after flagging; follows a split and a join (all covering lines, joined); falls back to the kept text when the machine's words differ or the transcript is gone.
3. **Clock and timeline in the core.** `case::clock_plus(at, seconds) -> Option<String>` (same result as the window's `clockAt`, across midnight and a leap day); placement helpers in `export.rs`. Unit tests.
4. **Documents.** `document` for the three kinds. Tests in `tests/export.rs` on a hand-built case and transcripts: every item of "Head of every export" present; marks; speaker names; a shared-track video's times converted and out-of-range lines dropped; merged order; flags with and without quote, with a gone video; wrapping never exceeds 84 and never splits a word shorter than the line.
5. **PDF.** `pdf::render(rows, title) -> Result<Vec<u8>>`. Tests: starts `%PDF-1.4`, ends `%%EOF`; every cross-reference offset points at its object; page count for 0, 54, 55 rows; parentheses and backslashes escaped; a curly quote and `ñ` encoded as Windows-1252; a Cyrillic or CJK character refused with its name in the message.
6. **CSV and `export`.** Tests: quoting of commas, quotes and line breaks; refusal to write onto a source or into the case folder; nothing left behind when refused; an existing file replaced.
7. **Session and commands.** `add_flag(source_id, local_s, note, line: Option<(String, usize)>)`, `set_flag_note`, `remove_flag` returning `CaseView`; `flags() -> Vec<FlagView { flag, quote_now }>`; `export(what, format, to)`. The app passes its name and version. Tests in `tests/session.rs`.
8. **Front end: flags.** `flags.ts`: `placedFlags(flags, cams)` (timeline time or null, sorted, gone ones last), `anchorFor(cams, listenId, T)` (the listened-to camera if it is recording at T, else the first that is). Store: `flag(sourceId, localS, note, line?)`, `noteFlag`, `unflag`, with `flags` read again after any change to the case or its lines. `FlagsPanel.tsx`: list with time, note (edited in place), quote, remove; click jumps. A "Flag this moment" button and the `F` key; "Flag" on a picked transcript line. Marks on the timeline strip.
9. **Front end: export dialog.** What (this video's transcript, all cameras, flags), format, a save dialog, the result or the reason it was refused.
10. **Docs**: `CLAUDE.md`, `README.md`, amendments here.

Work on a `flags-exports` branch, a commit per task, merged when the checks pass on Linux and Windows in CI and on macOS here.

## What a review of this work should look hardest at

1. A flag made before a correction quotes the corrected text; one whose transcript was remade quotes what it kept (task 2).
2. A time in an export for a video that shares a track is a position in that video's own file, not the transcribed one's (task 4).
3. Text the PDF cannot show is refused, not mangled (task 5).
4. An export can never land on an original or in the case folder (task 6).
5. A note or quote with commas, quotes or line breaks survives CSV (task 6).

## Known limits, by decision

- PDFs for writing outside Windows-1252 (Polish, Cyrillic, Greek, Arabic, Hindi, Chinese, Japanese, Korean and others) are not made; the text file is. Lifting this means shipping fonts.
- US Letter only.
- Exports are not recorded in the case's processing log, so that exporting never needs to change the case.

## Amendments made during execution

These override the text above.

- **`quoted` answers the text and whether a person corrected any of it**, so that a quote can carry the same mark as a transcript line.
- **The session gives quotes as they read now by flag id** (`quotes`), not a list of flag views: the flags themselves are already in the case the window holds.
- **Positions in the flag list are to a tenth of a second** (`H:MM:SS.t`); transcript lines are to the second.
- **The CLI has an `export` command**, used to check the files against other programs.
- **The CSV starts with a byte-order mark**, without which spreadsheet programs misread accents.
- **A flag made with the button or the F key is kept against the video being listened to**, or the first one recording if that one is not.

### Checked

- macOS: `cargo test --workspace`, clippy, and the front end's typecheck, tests and build.
- PDFs of a real case (14 and 82 pages), made from the command line, open without complaint in `pdftotext`, `pdfinfo` and Ghostscript, and every row of the text export is found in the PDF's text.

### Not yet checked

- Nothing of this stage has been looked at on screen: the flags panel, the marks on the timeline, the F key, the export dialog and its save dialog.
- No export has been read by a person for whether it says what it should.
- The PDFs have not been opened in Preview, Adobe Reader or a browser, nor printed.
