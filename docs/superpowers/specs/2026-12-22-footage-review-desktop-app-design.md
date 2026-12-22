# Footage review desktop app: design

Date: 2026-12-22. Status: approved by the project owner on 2026-12-22.

Lines marked **(call)** are decisions made while writing this up, not ones the project owner stated. They are open to correction.

## Intent

People who obtain police recordings of their own encounter (body cam, dash cam, in-car cam) usually receive several long video files with no way to watch them together and no transcript. This project turns a working proof of concept (`review.py` and `viewer.html` in this folder) into a free, open-source desktop app, published on GitHub, that a citizen installs on their own computer to:

- play all their videos in sync on one timeline,
- get a transcript of each video that they can correct and label by speaker,
- flag moments and export them with timestamps for a complaint, an investigation, or court,
- reopen a reviewed case later and move around it quickly.

The reason it is a local desktop app: the footage is sensitive, and the person reviewing it should not have to trust a server or have technical skills.

## Goals

1. A citizen with no technical background can install the app, add their videos, and reach a synced, transcribed review without a terminal, an account, or any other install.
2. Runs on Windows, macOS, and popular Linux distributions.
3. Footage, audio and transcripts never leave the computer.
4. Everything the app tells an investigator (a time, a quote) can be traced back to an exact position in a named, fingerprinted original file.
5. A reviewed case reopens instantly with all flags, corrections and labels in place.

## Non-goals (first release)

- Hosting for other people, accounts, or multi-user collaboration.
- Automatic speaker identification. Speaker labels are assigned by hand.
- Cutting clips, redaction, or any video editing.
- Translating transcripts.
- Audio-only inputs (911 calls, radio traffic) and vendor formats that ffmpeg cannot read.
- Mobile.

## Anti-goals

- **Altering originals.** The app never writes to, renames, or moves a source video.
- **Sending data out.** No telemetry, analytics, crash upload, or cloud transcription. The only network use is downloading the speech model and checking GitHub for a new version, and the app says so before doing either.
- **Judging conduct.** The app never characterises what happened or suggests that something was misconduct. It shows, transcribes, and records the reviewer's own notes.
- **Passing machine output off as fact.** Every transcript view and export states that the text is machine-generated, and which lines a person has corrected.
- **Real footage in the repository.** No actual recordings, transcripts, or names from any real case in the repo, its tests, its issues, or its screenshots.

## Constraints

- Many users have an ordinary Windows laptop with no usable GPU. Transcribing an hour of audio may take hours; that must be survivable (progress, pause, resume after closing the app).
- Recordings are long (the proof-of-concept set is four files of about 82 minutes each) and large.
- Volunteers maintain it. Prefer few languages, few moving parts, and a build that GitHub Actions can do end to end.
- The project owner's Node conventions apply to the frontend: pnpm only, exact `packageManager` pin, and any Node HTTP server script (including the Vite dev server) prefixed with `cross-env NODE_OPTIONS=--max-http-header-size=65536`.
- No AI attribution in commits, PRs, code or docs.

## Approaches considered

| Approach | Trade-off | Outcome |
|---|---|---|
| Electron, sync logic rewritten in TypeScript | Same browser engine everywhere, so video behaves the same on every system; large download | Recommended at first; not chosen |
| GPUI (Rust-native UI) | Small and fast; no video element, no audio, no text input, pre-1.0 API, no packaging guidance | Spiked; playback worked on macOS (30 fps on four cameras, about 20 ms behind the clock) at the cost of a hand-built player. Not chosen |
| Tauri with `review.py` bundled as a Python helper | Least rewriting; packaging Python with numpy, scipy and Whisper for three operating systems is fragile | Not chosen |
| **Tauri with a Rust core** | One installer with no Python; the existing viewer carries over; depends on each system's own web view for video | **Chosen by the project owner** |

### What the Tauri spike found (macOS, Apple Silicon)

- The existing viewer ran with two lines changed, loading videos from disk through Tauri's asset protocol.
- Cameras sat 20–54 ms apart in steady playback and up to 171 ms apart after a jump, because the viewer only corrects a camera once it is 300 ms off.
- One of the four files (704x480 H.264, same profile and level as a file that worked) reported a picture size of 0x0 in the web view while its clock advanced. Cause not yet known.
- Nothing has been run on Windows or Linux.

These findings shape two requirements below: tighter sync, and a playback fallback that is part of the first release rather than a later nicety.

## Design

### Shape

A Tauri 2 application.

- **Core (Rust):** case storage, file fingerprinting, audio decoding, camera sync, transcription, exports. Written as a library crate with no UI dependency, so it can be tested on its own and could later sit behind a different front end.
- **Front end (web view):** TypeScript with React and Vite **(call: React for the size of its contributor pool)**. Holds the case list, import flow, synced viewer, transcript editor, flags, and export screens.
- **Bundled helpers:** ffmpeg and ffprobe, shipped inside the installer. Use an LGPL build **(call)**.
- **Speech to text:** whisper.cpp. Whether it is linked into the core or shipped as a helper program is the builder's choice.

### Cases

A case is a folder the user chooses. It holds plain, readable files **(call: JSON files rather than a database, so a case can be copied, backed up, or inspected by hand)**:

- the list of source videos, each with its original path, size, SHA-256 fingerprint, and duration;
- sync results: each camera's offset on the shared timeline, the confidence of that measurement, the drift check, and any manual adjustment;
- the wall-clock anchor, if set;
- the speaker list;
- one transcript per audio track: the machine's segments, kept unchanged, plus the reviewer's corrections and speaker labels stored separately on top;
- flags;
- a processing log: what was run, when, with which app version and which speech model;
- derived audio and any playback copies, which are safe to delete and are rebuilt on demand.

Source videos are referenced where they are, not copied **(call: they are large; copying doubles disk use)**. If a video has moved, the app asks the user to find it and accepts it only if the fingerprint matches.

The app keeps a list of recent cases outside the case folders. Opening a case goes straight to the viewer with no reprocessing.

### Import and processing

The user creates a case and adds video files (drag and drop or a file picker). The app then runs these stages, each resumable and each skipping work already done:

1. **Fingerprint** every file.
2. **Decode audio** to 16 kHz mono through ffmpeg, dropping a silent stereo channel when there is one.
3. **Sync.** Port the method in `review.py`: 10 ms log-energy envelopes, FFT cross-correlation of every pair, a robust confidence score, offsets chained along the most confident links, and a re-measurement in 10-minute windows to detect drift. Cameras whose audio is the same recording are grouped into one track and transcribed once.
4. **Transcribe** each track with word-level timing.

The Rust sync must reproduce the proof of concept's result on the owner's four files to within 0.05 s. The reference is `out/sync.json` in the proof-of-concept folder: first body cam 90.63 s, dash cam 0.02 s, in-car cam 0.00 s, second body cam 91.30 s. The builder works on the owner's machine and may run code against those files there, including to diagnose the file that showed no picture in the spike. The files, and anything derived from them, never go in the repo. Repo tests use synthetic audio.

**Drift (call).** Each camera's place on the timeline is an offset plus a rate (default 1.0), not an offset alone, so that `local = (T - offset) * rate`. The proof of concept measured real drift of about 10 ms per 10 minutes between the dash cam and a body cam, which is roughly 50 ms over the recording and close to linear. The windowed measurements also contain occasional wild values (one window read 4.6 s off), so the rate is fitted robustly and outlier windows are discarded. If the windows do not fit a line, the app keeps the constant offset and warns that this camera's sync may wander.

**Adding and removing videos (call).** A case stays editable: agencies often release footage in batches. So that this is safe, flags, corrections and speaker labels are stored against a position in a specific original file (or its audio track), never against the shared timeline. Adding a video re-runs sync and grouping; if a newly added camera starts earlier, the timeline's zero moves and nothing stored needs rewriting. If grouping changes so that two tracks become one, the transcript that already has corrections is the one kept.

When sync confidence is low, or a file has no usable audio, the app says so plainly and lets the user place that camera by hand: nudge its offset while watching two cameras side by side **(call: automatic sync will fail on some footage, for example cameras with a silent pre-event buffer, so a manual path is required)**.

The user can start reviewing video as soon as sync finishes; transcription continues in the background and lines appear as they complete.

### Speech model

- Downloaded on first use from a pinned URL with a checksum, with a progress bar and a clear statement of size. Not bundled in the installer **(call: keeps the installer small and lets the model be chosen per machine)**.
- Two choices: a best-quality model (large-v3-turbo class) and a smaller, faster one for slow computers. The app recommends one from the machine's hardware and shows a time estimate. Exact model files and quantisation are the builder's choice.
- GPU acceleration on Apple Silicon. CPU on Windows and Linux in the first release.
- Spoken language is auto-detected with a manual override per case **(call: many encounters are not in English)**.

### Viewer

Carries over from `viewer.html`: a grid of cameras on one timeline, a choice of whose audio to hear, play and pause, jumps, playback speed, an activity strip, and a searchable transcript that follows playback.

Changes:

- **Tighter sync.** Target: four cameras within 50 ms of each other in steady playback, and back within that 1 s after a jump, on a mid-range laptop about five years old with no separate graphics card **(call on the envelope)**. Technique is the builder's choice.
- **When a machine cannot keep up (call).** The app steps down rather than failing: first it plays lower-resolution playback copies, then it keeps one or two cameras live and shows the rest as stills that update on pause. A platform that only reaches the target in a stepped-down mode still ships. A platform where even one camera with audio cannot play reliably reopens the choice of Tauri for that platform.
- **Playback fallback.** On import, the app checks that the web view can actually show each file's picture. If it cannot (unsupported codec, a file like the one in the spike, or missing codecs on Linux), the app makes a playable copy inside the case folder and plays that instead. The original remains the file of record: fingerprints, timestamps and exports always refer to the original. The copy's codec is the builder's choice, within what an LGPL ffmpeg build and each system's web view allow.
- **Wall-clock time is optional.** The user pauses on a frame that shows the burned-in timestamp and types what they see. Without it, everything uses video time.
- Videos are served to the web view through Tauri's asset protocol, with access limited to the files of the open case.

### Transcript editing

- The reviewer can correct the text of any line. The machine's original text is kept and can be shown or restored.
- The reviewer keeps a list of speakers for the case and assigns one to a line, or to several selected lines at once.
- The reviewer can split a line in two at a word boundary and merge a line with the next one. This was decided by the project owner: speech-to-text often puts two speakers in one line, and a per-line label would then misattribute half of it. Word-level timing from transcription is what gives each half of a split its own start and end time.
- The machine's segments are still kept unchanged underneath. The reviewer's version is stored as its own list of lines, each recording which machine words it came from, so any line can be traced back and restored. Once a line's text has been edited by hand, a split falls at the nearest word whose timing is still known.
- Each camera's audio track has its own transcript, so the same speech may need labelling on more than one track. Carrying labels across tracks automatically is not in the first release.
- Low-confidence lines stay visibly marked until corrected.

### Flags

A flag is a moment on the shared timeline with the reviewer's note and, when made from a transcript line, that line's quote. Flags are stored in the case, listed in a panel, marked on the timeline, and jump to their moment when clicked.

### Exports

Written to a location the user chooses. All are produced on the computer with no network and no extra software.

- **Transcript per video**, as PDF and plain text. Each line has its time and speaker. A merged all-cameras transcript is also available.
- **Flag list**, as PDF and CSV. Each entry has the note, the quote if any, the wall-clock time if set, and the position in each video file by file name.
- Every export carries: the file names and SHA-256 fingerprints of the originals, the app version and speech model, the date, a statement that the transcript is machine-generated, and a marker on lines a person corrected.

How the PDFs are generated is the builder's choice.

### Distribution

- Source and releases on GitHub. Installers built by GitHub Actions on a version tag.
- Windows 10 and 11 (x64): installer. macOS (Apple Silicon and Intel): disk image. Linux (x64): AppImage, .deb and .rpm, covering Ubuntu, Debian and Fedora **(call on the exact list)**.
- **Testing reality.** The project owner has a Mac and, for now, no Windows or Linux machine. So the first release is tested on macOS, and the Windows and Linux installers are built by GitHub Actions and published clearly labelled as untested previews until someone confirms them on real hardware. Automated builds prove the app compiles and starts; they do not prove video plays well.
- **Built-in playback check (call).** To let volunteers do that confirmation, the app includes a self-test that plays four generated test videos (not the user's footage) in sync for about half a minute and reports frame rate, how far apart the cameras were, and system details as text the user can paste into a GitHub issue. A platform loses its preview label once reports from real machines show it meeting the target.
- Linux video depends on GStreamer codecs in the system web view. Prove playback on Ubuntu and Fedora early; bundle the media framework in the AppImage if needed. The playback fallback above is the safety net.
- The app checks GitHub for a newer version and tells the user; it does not install updates silently. The check can be turned off **(call)**.
- Code signing needs an Apple Developer account and a Windows certificate. Until the project has them, installers are unsigned and the README explains the warning each system shows. The build is set up so signing can be switched on by adding secrets.
- Licence: Apache-2.0 **(call)**.
- English interface in the first release, with text kept in one place so translations can follow.

### Order of work

1. Core library: fingerprint, decode, sync, checked against the proof of concept.
2. Tauri shell with cases and the synced viewer, including the playback check and fallback. Prove video on Windows and Linux here, before anything else is built on top.
3. Transcription with model download, progress and resume.
4. Transcript correction and speaker labels.
5. Flags and exports.
6. Installers and release automation for all three systems.

## Left to the builder

- whisper.cpp linked in or as a helper; exact model files.
- Sync-tightening technique in the viewer.
- Codec and settings for playback copies.
- PDF generation method.
- File layout inside a case folder, within the "plain readable files" rule.
- State management and component structure in the front end.
- Test tooling.

## Open items for the project owner

- **Name.** Working name **Plainview** (after the "plain view" rule in search law, turned around so the citizen is the one looking), accepted by the owner subject to trademark concerns. A quick web search on 2026-12-22 found two US trademark records for PLAINVIEW, both cancelled (one from 1999 for camera image-processing hardware and software, cancelled 2010; one from 2013, cancelled 2020), and no existing police-footage app or prominent GitHub project of that name. That is not a clearance: the USPTO register and app stores have not been searched directly. The name becomes hard to change at the first public release, because the app identifier fixes where settings are stored on users' computers, so a proper check must happen before then. Until then keep the name in one place in the code and build config.
- **Repository location (call).** A new folder outside the one holding the real recordings, for example `~/Documents/<name>`.
- Whether to pay for code signing from the start.
