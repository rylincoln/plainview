# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Plainview will be a local desktop app (Tauri 2, Rust core, React front end) for reviewing police recordings of one encounter from several cameras: synced playback, transcripts, flags, exports. Stage 1 of 6 is done: a Rust core library that fingerprints videos, decodes their audio and places every camera on one shared timeline, plus a command-line harness for acceptance checks. Stage 2 (app shell and synced viewer) is built but not yet checked by hand; see "Not yet checked" in its plan. Stages 3 (transcription), 4 (correcting transcripts and labelling speakers), 5 (flags and exports) and 6 (installers and release automation) are built on top of it. Versions 0.1.0 and 0.2.0 are out as test builds for every system. Version 0.3.1 is the first release, for Macs with Apple Silicon only, published at the owner's word before the hand check of the installed copy (`docs/release-checklist.md`) was done; there is no 0.3.0. The other systems stay on 0.2.0. Pushing a tag or publishing a release is done only when the owner asks. `docs/screenshot.png` in the README shows made-up clips, as the synthetic-data rule requires.

- Spec for the whole app: `docs/superpowers/specs/2026-12-22-footage-review-desktop-app-design.md`. Read it before adding a stage or making a product decision; its anti-goals and "order of work" bind later stages.
- Plan for stage 2: `docs/superpowers/plans/2026-12-22-plainview-app-shell-viewer.md`.
- Plan for stage 3: `docs/superpowers/plans/2026-12-22-plainview-transcription.md`.
- Plan for stage 4: `docs/superpowers/plans/2026-12-23-plainview-transcript-editing.md`.
- Plan for stage 5: `docs/superpowers/plans/2026-12-23-plainview-flags-exports.md`.
- Plan for stage 6: `docs/superpowers/plans/2026-12-23-plainview-installers.md`.
- Design and plan for the first release: `docs/superpowers/specs/2026-12-25-first-release-apple-silicon-design.md`, `docs/superpowers/plans/2026-12-25-plainview-first-release.md`.
- Plan for the core: `docs/superpowers/plans/2026-12-22-plainview-core-sync.md`. Read it before changing sync, track grouping, decode or case storage.
- In every plan the section "Amendments made during execution" overrides the text above it and lists known limits.

## Commands

If `cargo` is not on PATH (Homebrew rustup): `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"`.

Tests need `ffmpeg` and `ffprobe` on PATH; they build their own media with ffmpeg. Building needs `cmake` and a C++ compiler, for whisper.cpp.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

cargo test -p plainview-core --test sync                      # one test file
cargo test -p plainview-core --test sync twins_share_a_track  # one test

pnpm install
pnpm typecheck && pnpm test && pnpm build   # front end; Vitest, one file: pnpm test <path>
pnpm tauri dev                              # run the app
pnpm tauri build --no-bundle                # release binary, as CI builds it

cargo run --release -p plainview-cli -- sync --case <case-dir> <video>...
cargo run --release -p plainview-cli -- transcribe --case <case-dir> --model <model.bin> [--print]
cargo run --release -p plainview-cli -- export --case <case-dir> --what <video-id>|all|flags --to <file.txt|.pdf|.csv>
cargo run --release -p plainview-cli -- compare --case <case-dir> --reference <sync.json> [--tolerance <seconds>]
```

CI runs all of these except the `cargo run` lines and `pnpm tauri dev` on Linux and Windows. macOS is not in CI: run them locally on macOS before merging. Paths and process handling must work on all three.

The `release` workflow is separate: it runs on a `v*` tag, by hand, and on a push that changes it or `scripts/`, and builds and checks installers on Linux, Windows and Intel Macs. It makes no release and does not build for Apple Silicon, which is built only locally. The release itself is one disk image for Apple Silicon, made on such a Mac by `scripts/release-macos.sh` (plain: rehearsal; `--draft`: a draft release from the tagged commit; `--draft --replace`: again after a fix; `--draft --built`: from the file an earlier run made of this commit; `--notes`: the draft's text from `.github/release-notes.md`). The script never tags, pushes or publishes. The file that is published is the file a person checked with `docs/release-checklist.md`, never a rebuild. README, "Making a release", has the steps.

## Architecture

Cargo workspace of four crates: `plainview-core` (library, no UI dependency), `plainview-speech` (the whisper.cpp adapter, and the only crate that links it), `plainview-cli` (thin binary over the core) and `plainview-app` (`crates/app`, the Tauri 2 shell: commands over the core, no logic of its own). The front end is React + TypeScript + Vite: `package.json` and `vite.config.ts` sit at the repo root so the Tauri CLI finds `crates/app/tauri.conf.json`, and the sources are in `ui/`.

`pipeline::import_and_sync` is the one entry point that brings a case up to date. It runs three stages in order, saving after each unit of work so a second call resumes an interrupted run and does nothing when nothing changed:

1. **Fingerprint** (`fingerprint`): SHA-256 of each source. Re-run when size or mtime differ; changed content drops that source's audio and the case's sync.
2. **Decode** (`media`, `wav`): shells out to ffmpeg for 16 kHz mono, dropping a dead stereo channel, and writes `derived/audio/<id>.wav` in the case folder via a `.part` file. A missing WAV is decoded again.
3. **Sync** (`envelope` → `correlate` → `drift` → `sync`): 10 ms log-energy envelopes, FFT cross-correlation of every pair with a confidence `z`, offsets chained along the most confident links, windowed lags fitted to a per-camera clock rate, then sources whose audio is the same recording grouped into tracks (metadata only).

`case` owns the case folder: `case.json` (sources, sync result, manual offsets, processing log; versioned, written atomically) plus `derived/`, which is safe to delete. Sources are referenced by path, never copied. `versioned` is the one place that says how a versioned JSON file in the case folder (`case.json`, a machine transcript, the reviewer's work) is read and replaced: the version is checked before anything is made of the contents, and a save is written beside the file, read back, flushed and renamed over it.

`playback` makes what the window can show: playback copies of sources the web view cannot play (in `derived/playback/`, only ever shown, never the file of record) and generated clips for the self-test.

### Transcripts

`transcript` holds what a machine transcript is and how one is made: `transcripts/machine/<source-id>.json` in the case folder, one per audio track, with word times in that source's own seconds. It is not under `derived/`, because later stages point into it and it is slow to remake. A track is transcribed in pieces of about five minutes, cut at the quietest moment nearby, and each piece is saved when done; `next_job` → `hear` → `keep` is one piece, and `transcribe_until` loops them. The model is behind the `Transcriber` trait: `plainview-speech` is the real adapter, and tests use scripted fakes, so no test needs a model.

Word times come from whisper.cpp's DTW alignment, not its ordinary token times, which run seconds early after a pause (`segment_of` in `crates/speech/src/lib.rs` has the rule). Two tests are off by default because they need a model or the network; their headers say how to run them (`crates/speech/tests/real.rs`, the last test in `crates/app/tests/models.rs`).

`review` holds the reviewer's version on top of that, in `transcripts/reviewed/<source-id>.json`: only the lines the reviewer has corrected, labelled, split or joined, each naming the machine words it is made of by their count across the whole transcript. The machine's file is never written by it. `review::Review` is a source's transcript read once with the reviewer's lines on top: it is the one place that turns the two files into the lines a person sees (the window shows nothing else, and exports use it too), that says what a flag's quote reads now, and that writes a reviewed file. Every edit, putting set-aside work back included, ends in `Review::store`, which checks the result as strictly as a file read from disk and keeps the work in use if the new lines cannot be saved. Reviewer's work is never deleted by the app: when the machine transcript under it goes or is begun again, `review::forget` and `keep` rename it to `<id>.<time>.set-aside.json`. Each stored line also keeps the machine's words it was made of (`Kept::heard`), which is what lets set-aside work be put back: `review::put_back` returns a line only where those words still stand at about the same moment in the recording (`heard_s`; the same words said at another time are another line), and answers the rest for the reviewer to redo (`weigh` says the same without writing). A file from before they were kept goes back by position alone, and only on a transcript of the same sound, model and language. Speakers are in `case.json`; their ids are never given out twice.

### Flags and exports

A flag (`case.json`) is a position in one source's own file, never a timeline time, so it holds when videos are added; a flag whose source is removed stays in the case. A flag made from a transcript line keeps a `Quote`: the machine words it covers and how they read then. `review::quoted` gives the line as it reads now while those words are unchanged, and the kept text once the transcript has been made again.

`export` builds each document once as rows of at most 84 characters (`export::document`); the text file is those rows and `pdf::render` pages the same rows in the fixed-width faces every PDF reader has, so nothing is embedded or measured. That is why a PDF is refused for any character outside Windows-1252, never approximated. Every export names all originals with their fingerprints and gives each time as a position in a named file. `export` refuses to write onto a source or inside the case folder. The app's name and version are passed in (`Stamp`), which keeps the name out of the core.

### Installers

`crates/app/tauri.release.conf.json` is merged over `tauri.conf.json` only for a release build (`pnpm tauri build --config ...`); the base file keeps bundling off, so tests and `--no-bundle` builds need nothing extra. ffmpeg and ffprobe travel as a resource folder, `ffmpeg/bin`, not as Tauri "sidecars", which a `.deb` would install as `/usr/bin/ffmpeg`. `scripts/fetch-ffmpeg.mjs` (Windows, Linux) and `scripts/build-ffmpeg-macos.sh` put them in `crates/app/ffmpeg/`, which git ignores; both pin what they take by SHA-256. Programs are looked for in the folder from Settings, then the bundled one, then `PATH` (`Session::tools`). An installed app started with `--tools-report <file>` writes which ones it would use and quits; the release workflow and the release script check every installer that way.

The check for a new version (`update.rs`) counts a release only if it has a file for this kind of computer (`Computer::takes`, by how the file's name ends), so a release for one system is not announced on the others.

### App

- `crates/app/src/session.rs` holds all app logic (open case, the one running import, recent cases, settings) and has no Tauri dependency, so `crates/app/tests/session.rs` tests it without a window. Every change to a case, long or short, is made under a `Claim` (`Session::claim`), which is what keeps two writers off one `case.json`. `commands.rs` is a thin Tauri layer over it whose only own work is granting the web view access to the open case's videos. Long work runs on a thread and reports through the `import` and `copy` events.
- Transcription runs beside other work and takes the `Claim` only for the moment it saves a piece, so the case stays editable for the hours it can take.
- Front end: `caseStore.ts` owns the open case in the window: its view, the running import, what this computer can show of each video, and its transcripts. Components ask it for every change and never call a case-changing command themselves, because it keeps the rules that follow a change (line up again, check new videos for a picture). It reaches the app side only through its `Backend`, which the tests fake.
- Front end: `computerStore.ts` owns what belongs to this computer and not to a case: settings, the notice of a newer version, and the speech models and their download. It keeps the window's half of the network rule: nothing is asked about new versions until the settings say the user allowed it, and then once per run. Like the case store it reaches the app side only through an injected backend, which its tests fake.
- Front end: `timeline.ts` (the timeline rule), `follow.ts` (how a muted camera is brought back in step) and `measure.ts` (self-test verdict) are pure and unit-tested. `player.ts` drives the `<video>` elements every frame, outside React; components read from it through `usePlayer`. All user-facing strings live in `text.ts`.
- Playback sync was tuned against real web-view behaviour (speed changes cost time; the audio camera stutters on start). Before changing `follow.ts` or `player.ts`, run the self-test and compare: `pnpm tauri build --no-bundle && ./target/release/plainview-app --self-test`. Build with `VITE_SELF_TEST_TRACE=1` to get a frame-by-frame trace in the report. The test window must stay in view: a covered web view stops drawing.

Shared constants: `SR = 16_000` and `HOP = 160` in `lib.rs`.

Timeline rule, used everywhere: `local = (T - offset_s) * rate`, where `T = 0` is the start of the earliest placed camera.

Tests are integration tests, one file per module in `crates/core/tests/`, with synthetic envelopes, audio and media built by `tests/common/mod.rs`.

## Rules

- **Synthetic data only.** No real footage, audio, transcripts, file names or people's names from any real case in the repo, tests, fixtures, commit messages or docs. The acceptance check against the owner's recordings runs locally through `plainview-cli compare`; its inputs and outputs stay outside the repo.
- **Sources are read-only.** The core never writes to, renames or moves a source video, and refuses a source inside the case folder.
- **No network access**, with two exceptions, each only after the user has said yes: `crates/app/src/models.rs` downloads a speech model, and `crates/app/src/update.rs` asks GitHub for the versions of the newest releases, test versions ("pre-releases") included (nothing is sent but the request, and nothing is installed). Nothing else in the core or the app may open a connection, and no video, audio or transcript is ever sent anywhere.
- **External programs get an argument list**, never a shell string.
- **One source's decoded audio in memory at a time.**
- **The name "Plainview"** appears only in crate names, the binary name, the `repository` address in `crates/app/Cargo.toml`, `crates/app/tauri.conf.json` (product name, window title, identifier) and `README.md` (it may still change before first release). Keep it out of code and messages.
- Licence: Apache-2.0, the stock text with no copyright line; add none to `LICENSE` or as file headers.
- Conventional commit messages (`feat:`, `fix:`, `test:`, `docs:`, `chore:`).
- pnpm only, with the exact `packageManager` pin; any Node HTTP server script is prefixed with `cross-env NODE_OPTIONS=--max-http-header-size=65536`.
