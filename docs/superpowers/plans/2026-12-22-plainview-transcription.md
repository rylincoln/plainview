# Plan 3: transcription with model download, progress and resume

Goal: after a case is lined up, the app transcribes each audio track in the background with word-level timing. The viewer shows a transcript that follows playback and can be searched. A stopped or crashed transcription carries on where it left off. No editing, speakers, split or merge (plan 4); no flags or exports (plan 5); no installers (plan 6).

## Before starting: two things from plan 2 are still open

The spec's order of work says to prove video on Windows and Linux in stage 2 "before anything else is built on top". That has not happened, and neither has the acceptance on macOS with your four recordings.

- **What plan 3 depends on:** only the transcript panel in the viewer. The speech code, storage and resume sit in the core and do not care whether video plays.
- **What I propose:** build plan 3 now, and keep the plan 2 acceptance as an open item that must be closed before plan 6 (installers). If Windows or Linux playback later reopens the choice of Tauri, the core work survives and only the panel is redone.

## Layout

- `crates/speech/` (`plainview-speech`): a new crate that turns 16 kHz mono audio into timed words. It is the only crate that links whisper.cpp, so the core's tests stay fast and need no C++ build.
- `crates/core/src/transcript.rs`: what a transcript is, where it is stored and how an interrupted one is resumed. It knows a `Transcriber` trait, not whisper.
- `crates/core/src/pipeline.rs`: a fourth stage, `transcribe`, separate from `import_and_sync` so that reviewing can start when sync ends.
- `crates/app/src/models.rs`: model list, download and checksum. This is the one place in the whole project that uses the network.
- `ui/src/Transcript.tsx` and a pure, tested `transcript.ts` (which line is current, search).

## Tasks, in order

1. **Transcript format and storage.** One file per transcribed track, `transcripts/machine/<source-id>.json` in the case folder, keyed by the source whose audio was transcribed. Segments with text, start, end, a confidence, and words with their own times, all in that source's local seconds. Written atomically and versioned like `case.json`. Synthetic tests.
2. **The `Transcriber` seam.** A trait in the core: given samples and a language choice, yield segments. A scripted fake for tests; the whisper adapter in task 4 is the second, real adapter.
3. **Transcribe stage with resume.** Audio is cut at quiet moments into pieces of about five minutes, found from the loudness envelope the core already computes. Each finished piece is saved before the next starts, so a restart loses at most one piece. Tracks that share audio are transcribed once. A changed or removed source drops its transcript. Cancel signal as in import. One source's audio in memory at a time, as now.
4. **Whisper adapter.** whisper.cpp linked in through the `whisper-rs` crate, with Metal on Apple Silicon and CPU elsewhere. Word times from token timestamps. Language auto-detected on the first piece, with a per-case override stored in `case.json`.
5. **Models.** Two choices: best quality (large-v3-turbo class, quantised) and a small fast one. Each has a pinned URL, size and SHA-256 in the code. Download goes to the app's data folder through a `.part` file, shows size and progress, resumes a broken download, and refuses a file whose checksum is wrong. The app never downloads without being asked.
6. **Recommendation and time estimate.** A ten-second trial on generated audio measures this computer's speed with each model that is present; the app recommends one and says roughly how long the case will take.
7. **App commands and events.** Start, stop and resume transcription; model list, download, cancel download; set language. Transcription does not hold the case claim while it runs (it can take hours and you must still be able to place a camera by hand); it takes the claim only for the moment it writes.
8. **Front end: models and progress.** A dialog that states the download size plainly before anything is fetched; progress per track in the viewer's header; stop and resume.
9. **Front end: transcript panel.** A list of lines for the track being listened to, the current line highlighted and kept in view while playing, click a line to jump, search with next and previous, low-confidence lines visibly marked. Lines appear as pieces finish.
10. **CLI.** `plainview-cli transcribe --case <dir> --model <file>` for acceptance outside the window.
11. **Acceptance on macOS** with your four recordings, run locally: every track transcribed, interrupted once on purpose and resumed, spot-checked against the proof of concept's transcripts. Nothing from them enters the repo.

## Choices I'd make unless you object

- **whisper.cpp is linked in, not run as a helper program.** A helper would have to be installed by the user until plan 6 bundles it, which nobody will have. Linking costs a C++ build: CI gets a few minutes slower, and this Mac needs `cmake` (`brew install cmake`; it is not installed).
- **Machine transcripts are not under `derived/`.** `derived/` is safe to delete, but plan 4's corrections will point at words in these files, and a long recording takes a long time to redo.
- **Windows and Linux use the CPU**, as the spec says. CI builds and runs the fake-transcriber tests there; it never downloads a model.
- **Testing the real model.** One test, off by default, runs the real adapter on a model file you already have and checks that speech generated on this Mac comes back as the right words at about the right times. CI does not run it.
- **`CLAUDE.md` rule change.** "No network access in the core or the app" becomes "no network access except the model download in `crates/app/src/models.rs`, which only runs when the user asks".
- Work on a `transcription` branch, a commit per task, merged when the checks pass on Linux and Windows in CI and on macOS here.

## Settled

- Plan 3 is built with the plan 2 acceptance still open; that acceptance must be closed before plan 6.
- Models are downloaded from the whisper.cpp project's files on Hugging Face, pinned to one revision.

## Amendments made during execution

These override the text above.

- **Word times come from whisper.cpp's DTW alignment** (task 4 said token timestamps). The ordinary token times ran seconds early after a pause. An aligned time is taken as the moment a piece of text ends; `segment_of` in `crates/speech/src/lib.rs` has the rule. A model file whose name matches none of whisper.cpp's alignment presets falls back to the ordinary times.
- **The model is given one stretch of at most 30 s per call**, cut by the adapter at a quiet moment (`windows`). Two faults forced this. Left to move through a five-minute piece itself, the model fed on its own earlier text and repeated one line for minutes. And whisper.cpp aborts the whole program (an assertion in its alignment's median filter) whenever the model moves on by less than 0.16 s, which no setting prevents; with one stretch per call and `single_segment` that path cannot be reached. Lines are divided at the model's own time marks (`lines_of`).
- **Repeated lines** (`without_loops`): a line given three or more times running, faster than six words a second, is kept once; slower runs are kept whole; either way the lines are given a confidence of at most 0.3 so that the viewer marks them. Lines of punctuation alone are dropped.
- **The language is judged from the five loudest half minutes of the whole recording** (task 4 said the first piece), by adding up what the model thinks of each. A recording that opens with silence or noise was otherwise called Welsh. `Transcriber::languages` is the seam; a language set for the case skips this.
- **whisper-rs's safe abort callback is not used**: it hands whisper.cpp a pointer of the wrong type, which stopped runs at random. The adapter sets the raw callback itself.
- **Task 6 is done differently.** There is no ten-second trial. The suggested model follows from the hardware (the larger one on Apple Silicon or with twelve or more cores), and the time left is worked out from the progress of the run itself.
- **Downloads use the system's TLS** (`ureq` with `native-tls`), so no second TLS library is built.
- **The front end's panel file is `TranscriptPanel.tsx`**: `Transcript.tsx` would differ from `transcript.ts` only by case, which macOS and Windows cannot tell apart.

### Checked

- macOS, Apple Silicon, from the command line: four recordings (three audio tracks, 246 minutes) transcribed with both models; killed part-way and resumed; `case.json` unchanged by it. The larger model took about 7 minutes, the smaller under 4.
- Against the proof of concept's transcripts, by word counts and line times only: the larger model has 94%, 87% and 97% of its words on the three tracks, and of the lines matched nine in ten start within a second of the proof of concept's.
- The real-model test (`crates/speech/tests/real.rs`) and the real download test pass locally.

### Not yet checked

- The transcript panel, the model dialog and transcription started from the window have not been looked at on screen on any system.
- Windows and Linux: built and tested in CI with fake transcribers only. No model has been run there, and speed on a CPU alone is unmeasured.
- No transcript has been checked against what was actually said, only against another machine transcript.
- A run of repeats that crosses from one five-minute piece into the next is not caught.
- ffmpeg 9.1 on the Windows CI runner hung while a test built a video from audio that began with two minutes of exact silence (encoding, in the test helper; the test now uses a faint hiss). The app encodes only for playback copies, and whether one of those can hang the same way on a real recording with a long muted stretch has not been tried.
