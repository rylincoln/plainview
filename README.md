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

Version 0.3.1 is the first release, and it is for Macs with Apple Silicon:
get the disk image from the
[releases page](https://github.com/rylincoln/plainview/releases), and see
"Installers" for the warning macOS shows first. It was built and tested on
such a Mac, but nobody had installed that disk image and worked through a
whole case in it when it was published.

Windows, Linux and Macs with an Intel processor have the 0.2.0 test build,
on the same page. Nobody had run those installers by hand when they were
published, so reports of what works and what does not are the most useful
thing you can send.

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
  answered yes when it asked. It tells you when there is one that has a file
  for your kind of computer, test versions included, and installs nothing.
  The request carries the app's name and version and nothing about you or
  your cases; GitHub sees your internet address, as any website does. You can
  turn it off under Settings.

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

The release is a disk image for Macs with Apple Silicon. It is built and
checked on such a Mac with `scripts/release-macos.sh`, and a person installs
that very file and works through `docs/release-checklist.md` before it is
published. (0.3.1 went out before that check was done; its release notes say
so.)

For every other system there are only test builds: a setup program for
Windows 10 and 11, a disk image for Intel Macs, and a `.deb`, `.rpm` and
AppImage for Linux. GitHub Actions builds each one after the whole test suite
has passed on that system, and starts each installed app once to check that
it finds the ffmpeg inside it. That is all a machine can check: whether video
plays well on a given computer is for a person to see, and nobody has yet.

The installers carry `ffmpeg` and `ffprobe`, so nothing else needs
installing. They are separate programs under the LGPL; `THIRD-PARTY.md` says
where each build comes from. On Windows 10 the setup program may download
Microsoft's WebView2, which Windows 11 already has.

**The installers are not signed**, because signing needs paid certificates
the project does not have. So each system warns before running one:

- **macOS:** the first time you open the app it is refused. Open System
  Settings, go to Privacy & Security, and choose "Open Anyway".
- **Windows:** "Windows protected your PC". Choose "More info", then "Run
  anyway".
- **Linux:** make the AppImage runnable first (`chmod +x`).

Every release lists SHA-256 checksums of its files in `SHA256SUMS.txt`.

### Making a release

A release is made on a Mac with Apple Silicon and holds one file, the disk
image for such Macs. Needs `gh`, signed in.

1. Set the new version in `crates/app/tauri.conf.json`, `package.json` and
   each crate's `Cargo.toml`; `node scripts/check-version.mjs` checks that
   they agree. Write `.github/release-notes.md` for it.
2. Rehearse: `sh scripts/release-macos.sh`. It runs every test, builds the
   disk image, checks that the app in it finds its own ffmpeg, and leaves
   the file and its checksum in `target/release-out/v<version>/`.
3. Tag that commit `v<version>` and push the tag.
4. `sh scripts/release-macos.sh --draft` does the same again from the tagged
   commit and leaves a draft release on GitHub.
5. Download the disk image from the draft in a browser, install it, and work
   through `docs/release-checklist.md`.
6. Put what was checked into the release notes, here and in the plans, and
   commit that; the tag stays where it is. `sh scripts/release-macos.sh
   --notes` gives the draft the notes as they now read.
7. Publish the draft.

The script never sets a version, makes or pushes a tag, or publishes. If the
check finds something that has to be fixed first, fix it, move the tag to the
new commit, and run `sh scripts/release-macos.sh --draft --replace`, which
makes the draft again from the new build. Once a release is published, a fix
is a new version. Adding `--built` to `--draft` skips the tests and the build
and uses the file an earlier run already made of the same commit, for when
only the last step failed.

A tag no longer makes a release on GitHub. The `release` workflow builds and
checks the installers for Linux, Windows and Intel Macs on a tag, when started by hand
from the Actions page, and on any push that changes it or `scripts/`, and
attaches them to the run. To publish a test build for the other systems, take
the files from a run and make the release by hand (`gh run download`, then
`gh release create --prerelease`). To build an installer on your own
computer, fetch ffmpeg first (`node scripts/fetch-ffmpeg.mjs`, or
`sh scripts/build-ffmpeg-macos.sh` on a Mac), then:

    pnpm tauri build --config crates/app/tauri.release.conf.json

To move to a newer ffmpeg, change the pinned build and checksums at the top
of those two scripts.

Signing on macOS is wired in the workflow but has never been tried: it passes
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
