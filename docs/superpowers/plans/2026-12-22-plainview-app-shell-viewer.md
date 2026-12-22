# Plan 2: Tauri shell, cases and synced viewer

Goal: a desktop app where you create a case, add videos, watch import progress, and play every camera in sync on one timeline. No transcripts, flags or exports yet (plans 3 to 5); no installers (plan 6).

## Layout

- `crates/app/`: the Tauri 2 Rust side, a thin layer of commands over `plainview-core`.
- `ui/`: React + TypeScript + Vite, pnpm 12 with an exact `packageManager` pin, dev script prefixed with `cross-env NODE_OPTIONS=--max-http-header-size=65536`.
- App name and identifier live in one config file, since the name may still change.
- CI gains a job that builds the app and runs the front-end tests on all three systems.

## Tasks, in order

1. **Scaffold.** Empty Tauri window that starts on macOS and builds in CI on Windows and Linux.
2. **Core additions.** Playback-copy records and the optional wall-clock anchor in `case.json` (optional fields, schema stays at 1); a cancel signal for `import_and_sync`.
3. **Case commands.** Create, open, add videos, remove a video, set a manual offset; import runs in the background and sends progress events. Recent-cases list kept in the app's own data folder.
4. **Case list and import screens.** Drag and drop or file picker, per-stage progress, plain warnings for low-confidence or no-audio cameras.
5. **Viewer port.** Carry `viewer.html` over as React components reading the case: camera grid, shared timeline, audio choice, play, pause, jumps, speed, activity strip. Timeline maths (`local = (T - offset) * rate`) as a tested pure module.
6. **Tighter sync.** Replace the 300 ms hard-seek rule with small playback-rate corrections plus a seek only after jumps. Target: 50 ms steady, back inside it 1 s after a jump.
7. **Playback check and fallback.** On import, test each file in a hidden video element for a real picture. If it fails, make a playable copy in `derived/playback/` and play that; the original stays the file of record. Start with the file that showed 0×0 in the spike, since it is the known failing case.
8. **Step-down modes.** Lower-resolution copies, then one or two live cameras with the rest as stills.
9. **Manual placement.** Nudge one camera's offset while watching it beside another; saved through the core's manual offset.
10. **Wall-clock anchor.** Pause, type the burned-in time, timeline shows clock time.
11. **Playback self-test.** Four generated test videos played for about 30 s; reports frame rate, spread between cameras and system details as text to paste into an issue.
12. **Acceptance on macOS** with your four recordings, run locally; nothing from them enters the repo.

## Choices I'd make unless you object

- ffmpeg is found on PATH (or a folder set in the app) for now; bundling an LGPL build waits for plan 6.
- Playback copies use each system's own H.264 encoder where an LGPL ffmpeg has one (VideoToolbox on macOS, Media Foundation on Windows); the Linux encoder is settled inside task 7 by trying it in CI.
- Asset-protocol access is granted per file as a case opens and revoked when it closes.
- Tests: `cargo test` for commands, Vitest for timeline and sync-correction maths. Video playback itself is checked by the self-test, not by CI.
- Windows and Linux stay labelled untested previews: CI proves they build and start, nothing more.
- Work on a `tauri-shell` branch, a commit per task, merged when CI passes.

## Settled

- In-car camera: not known whether it showed a picture in the spike. Task 7 therefore starts as a diagnosis: load that file in the new shell, record what the web view reports and shows, and only then choose between a fix and a playback copy.
- pnpm is pinned to an exact 12.x version (from the `next-12` tag) in `packageManager`.

## Amendments made during execution

Where these differ from the text above, these are what the code does.

- **Layout.** `package.json`, `vite.config.ts` and `tsconfig.json` sit at the repository root, not in `ui/`, so that the Tauri CLI finds `crates/app/tauri.conf.json`. `ui/` holds the sources.
- **Access to videos.** The web view's asset scope has no way to take a grant back, so a file allowed when its case opens stays loadable until the app quits. Only the open case's videos and playback copies, and the self-test clips, are ever allowed.
- **New cases.** The user picks a place and a name; the case gets a new folder of that name there. A new folder can never contain the videos, which a case folder must not.
- **Removing and relocating videos** are core operations (`forget_source`, `relocate_source`). A relocated file is accepted only with the same SHA-256.
- **Sync during playback (task 6).** The listened-to camera sets the clock and is never sped up or slowed. Each other camera gets one held speed correction at a time, then a rest. WebKit loses about 25 to 35 ms at every change of speed, so the controller learns that loss from where each correction ends and allows for it. After a jump or on Play, every camera is paused at its place, the listened-to camera starts alone, and the others join 0.4 s on, because it stutters for its first few tenths of a second.
- **Playback check (task 7).** The check is a decoded frame, not the absence of an error. It cannot be made while the window is covered, so it waits until the window is in view. Its verdict is kept per computer, by fingerprint, in the web view's local storage, not in the case.
- **Playback copies.** The encoder is the first of the system's own H.264 encoder, libx264 and libopenh264 (on Linux: VP8 first) that the ffmpeg at hand both lists and can run. ffmpeg is still found on `PATH` or in a folder set in Settings.
- **Step-down (task 8).** Offered, not automatic: when cameras are more than 100 ms apart for over 30% of a stretch of playing, the viewer offers smaller playback copies (360 lines) or holding all but two cameras as stills.
- **Self-test (task 11).** Also runs unattended: `plainview-app --self-test` plays the test, prints the report and exits with a failing status if it did not pass.
- **Opening a case from the command line.** `plainview-app <case-dir>` opens that case on start.

### Checked so far

- Automated tests on macOS, Windows and Linux (core, app commands, front-end logic).
- The self-test on one Apple Silicon Mac: cameras within 15 to 45 ms of each other 95% of the time, and back together 0.68 s after a jump, over three runs.

### Not yet checked

- Task 12: the four real recordings have not been watched in the app, and it is not yet known whether the file that showed no picture in the spike shows one here.
- Manual placement, clock time, the step-down options and the import and case-list screens have been type-checked and built but not exercised by hand.
- Nothing on screen has been checked on Windows or Linux, and the self-test has not been run there.

### Known limits carried forward

- A playback copy starts at time zero. A source whose first video frame is not at zero would be shown that much early in its copy.
- The loss per speed change is learned per viewing session and shared by all cameras; a camera that behaves differently from the others is corrected less well.
- A source is checked for a picture once per computer. If a later system update breaks or fixes playback of that file, the stored verdict is stale until the web view's storage is cleared.
