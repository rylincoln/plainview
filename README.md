# Plainview

A desktop app for reviewing video recordings of one event from several
cameras. It runs entirely on your own computer.

- Puts the videos on one shared timeline, lined up by their sound, and plays
  them in step.
- Transcribes what is said on each recording, with a transcript you can
  search, correct and label by speaker.
- Lets you flag moments with your own notes.
- Exports transcripts and flagged moments as PDF, text or CSV, with every
  time given as a position in a named, fingerprinted original file.

Your videos are never changed, moved or copied, and nothing is sent anywhere.

## Status

Early development, and not yet released. There are no installers: for now
the app is built from source, as described below.

- Everything listed above is built and covered by automated tests on Linux
  and Windows, and by the same tests run on macOS.
- Lining up, transcribing and exporting have been run on real recordings on
  macOS (Apple Silicon) from the command line.
- The window itself has had little checking by hand, on any system, and
  playback has not been tried on Windows or Linux at all. Reports are
  welcome; see "Checking playback on your computer".

## Why this exists

I wrote this after a long encounter with police of my own. Afterwards I
requested every recording of it, and what came back was several long video
files from different cameras, with no way to watch them side by side and no
way to search what was said. I wanted something simple: play all the cameras
in step on one timeline, read and search a transcript, and note the moments
that matter with exact times.

My own case was minor. Other people have far more riding on footage like
this, and most of them are not programmers, so this is being released as free
open-source software that runs entirely on your own computer. Your videos
stay where they are, are never changed, and nothing is sent anywhere.

## Running the tests

Needs Rust (the version is pinned in `rust-toolchain.toml`), `ffmpeg`, and
`cmake` with a C++ compiler (the speech engine, whisper.cpp, is built from
source).

    cargo test --workspace

## Running the app

Needs Node, pnpm (the version is pinned in `package.json`) and, on Linux, the
WebKitGTK development packages listed in `.github/workflows/ci.yml`.

    pnpm install
    pnpm tauri dev

The app needs `ffmpeg` and `ffprobe`, either installed for the whole computer
or in a folder chosen under Settings.

### Transcripts and the one download

Transcribing needs a speech model, which is a large file (190 MB or 574 MB,
your choice). The app downloads it once, when you ask it to, from the
whisper.cpp project's files on Hugging Face, and checks it against a known
checksum before using it. That download is the only time the app uses the
internet. The transcribing itself runs on your computer: no video, sound or
transcript is sent anywhere.

A transcript is made by a machine and has mistakes in it, more so with wind,
radios and people talking over each other. Lines the model was unsure of are
marked. Check anything that matters against the recording itself.

You can correct any line, name the people heard and label lines with them,
split a line where a second person starts talking, and join a line to the
next. Pick a line in the transcript to see these. What the model heard is
kept underneath: a corrected line is marked as corrected, shows the model's
words when picked, and can be put back.

### Flags and exports

Flag a moment with the Flag button or the F key and write a note about it,
or pick a transcript line and flag that, which keeps the line as a quote.
Flags are listed beside the videos and marked on the timeline.

Export writes a file you can print or send: the transcript of one video, of
all videos in the order things were said, or the flagged moments with your
notes. Each file names every original video with its SHA-256 fingerprint,
gives every time as a position in one of those files, says that the
transcript was made by a machine, and marks the lines a person corrected.
Transcripts and flags can be saved as PDF or plain text, and flags also as a
table (CSV). A PDF made here can only show the letters of Western European
languages; for any other writing, save the text file.

### Checking playback on your computer

The app can play four generated test videos together for about half a minute
and report how well your computer keeps them in step. None of your own videos
are used. Start it from the list of cases ("Check playback on this
computer…"), or from a terminal:

    pnpm tauri build --no-bundle
    ./target/release/plainview-app --self-test

Keep the window in view while it runs. If you are trying the app on Windows or
Linux, the printed report is the most useful thing to put in an issue: so far
it has only been run on macOS.

## Command-line harness

For acceptance checks and debugging. Add videos to a case folder, sync them and
print where each one sits (needs `ffmpeg` and `ffprobe`; `--ffmpeg-dir <dir>`
is searched before `PATH`):

    cargo run --release -p plainview-cli -- sync --case <case-dir> <video>...

Transcribe every audio track of a synced case with a whisper.cpp model file,
carrying on from wherever an earlier run stopped:

    cargo run --release -p plainview-cli -- transcribe --case <case-dir> --model <model.bin> [--print]

Write a transcript or the list of flags to a file, as the app's Export does.
`--what` is a video's id (its `id` in the case's `case.json`), `all` or `flags`; the file
must end in `.txt`, `.pdf` or, for flags, `.csv`, and be outside the case
folder:

    cargo run --release -p plainview-cli -- export --case <case-dir> --what <video-id>|all|flags --to <file>

Check the case's offsets against a reference JSON file, which lists
`cameras` with a `file` name and an `offset` in seconds. It exits 0 only if
every camera is matched and within the tolerance (0.05 s unless given):

    cargo run --release -p plainview-cli -- compare --case <case-dir> --reference <sync.json> [--tolerance <seconds>]
