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

Your videos are never changed, moved or copied, and none of your videos,
sound or transcripts is ever sent anywhere.

![The app's window: three cameras playing in step beside a transcript and a flagged moment](docs/screenshot.png)

*Version 0.1.0 on a Mac. The three "cameras" are made-up sample clips: test
patterns with a scripted conversation spoken by a computer voice.*

## Status

Early development. Test versions, 0.2.0 the newest, are on the
[releases page](https://github.com/rylincoln/plainview/releases), with
installers for Windows, both kinds of Mac and Linux; see "Installers" for
which file to take and the warning your system shows first. Nobody had run
those installers by hand when they were published, so reports of what works
and what does not are the most useful thing you can send.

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
stay where they are and are never changed, and none of your videos, sound or
transcripts is ever sent anywhere.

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

Run from source like this, the app needs `ffmpeg` and `ffprobe`, either
installed for the whole computer or in a folder chosen under Settings. An
installed app brings its own.

### When the app uses the internet

Twice, and only when you have said it may:

- to download a speech model, when you ask for one (see below);
- to ask GitHub whether a newer version is out, each time it starts, if you
  answered yes when it asked. It tells you when there is one, test versions
  included, and installs nothing. The request carries the app's name and version and nothing about
  you or your cases; GitHub sees your internet address, as any website does.
  You can turn it off under Settings.

### Transcripts and the one download

Transcribing needs a speech model, which is a large file (190 MB or 574 MB,
your choice). The app downloads it once, when you ask it to, from the
whisper.cpp project's files on Hugging Face, and checks it against a known
checksum before using it. The transcribing itself runs on your computer: no
video, sound or transcript is sent anywhere.

A transcript is made by a machine and has mistakes in it, more so with wind,
radios and people talking over each other. Lines the model was unsure of are
marked. Check anything that matters against the recording itself.

You can correct any line, name the people heard and label lines with them,
split a line where a second person starts talking, and join a line to the
next. Pick a line in the transcript to see these. What the model heard is
kept underneath: a corrected line is marked as corrected, shows the model's
words when picked, and can be put back.

Making a transcript again sets your corrections and labels on the old one
aside; they are not deleted. The transcript panel then offers to put them
back. A line goes back only where the model has heard the same words at the same
moment again,
and the app shows you which lines will go back and which will not before it
changes anything. The ones that cannot go back are listed so you can make
them again by hand.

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

## Installers

A version tag makes installers on GitHub Actions and gathers them in a draft
release: a setup program for Windows 10 and 11, a disk image for Macs with
Apple Silicon and one for Intel Macs, and a `.deb`, `.rpm` and AppImage for
Linux. Each is built only after the whole test suite has passed on that
system, and each installed app is started once to check that it finds the
ffmpeg inside it. That is all a machine can check: whether video plays well
on a given computer is for a person to see.

The installers carry `ffmpeg` and `ffprobe`, so nothing else needs
installing. They are separate programs under the LGPL; `THIRD-PARTY.md` says
where each build comes from. On Windows 10 the setup program may download
Microsoft's WebView2, which Windows 11 already has.

**The installers are not signed**, because signing needs paid certificates
the project does not have. So each system warns before running one:

- **Windows:** "Windows protected your PC". Choose "More info", then "Run
  anyway".
- **macOS:** the first time you open the app it is refused. Open System
  Settings, go to Privacy & Security, and choose "Open Anyway".
- **Linux:** make the AppImage runnable first (`chmod +x`).

Every release lists SHA-256 checksums of its files in `SHA256SUMS.txt`.

### Making a release

1. Set the new version in `crates/app/tauri.conf.json`, `package.json` and
   each crate's `Cargo.toml`; `node scripts/check-version.mjs` checks that
   they agree.
2. Tag that commit `v<version>` and push the tag.
3. When the `release` workflow has finished, read the draft release it made,
   try an installer, and publish it.

The workflow drafts a release only when all four builds pass. If GitHub has
no Apple Silicon machine free, build that disk image on a Mac with the
commands below, and make the release by hand from it and the files attached
to the workflow run (`gh run download`, then `gh release create`).

To try the release build without a tag, start the `release` workflow by hand
from the Actions page; it also runs on any push that changes the workflow or
`scripts/`. The installers are then attached to the run and no release is
made. To build one on your own computer, fetch ffmpeg first
(`node scripts/fetch-ffmpeg.mjs`, or `sh scripts/build-ffmpeg-macos.sh` on a
Mac), then:

    pnpm tauri build --config crates/app/tauri.release.conf.json

To move to a newer ffmpeg, change the pinned build and checksums at the top
of those two scripts.

Signing on macOS is wired but has never been tried: the workflow passes
Tauri's signing variables (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`,
`APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`) from
repository secrets of the same names when they exist. Expect the two ffmpeg
programs inside the app to need signing too before Apple will notarize it.
Windows signing is not wired, since how it is done depends on the kind of
certificate.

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
