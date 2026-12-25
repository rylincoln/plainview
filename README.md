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

## Getting it

**On a Mac with Apple Silicon** (an M1 or later; "About This Mac" in the
Apple menu names the chip):

1. From the newest release on the
   [releases page](https://github.com/rylincoln/plainview/releases), download
   the file ending in `_aarch64.dmg`.
2. Open it and drag the app to Applications.
3. Open the app. macOS refuses it the first time, because the app is not
   signed: signing needs a paid certificate the project does not have. Open
   System Settings, go to Privacy & Security, and choose "Open Anyway".

Nothing else needs installing. To check that the download is whole, compare
`shasum -a 256 <the file>` with the checksum in the release notes.

**On Windows, Linux or a Mac with an Intel processor** there is no release
yet, only the 0.2.0 test build further down the same page, which nobody has
tried by hand. See "Test builds for other systems" below if you want to try
it and say what happens.

## Using it

Make a case, which is a folder of your choosing, and add your videos to it.
The app reads each one, lines them up by their sound and plays them in step.
The videos stay where they are; the case folder holds only what the app works
out and what you write.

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
back. A line goes back only where the model has heard the same words at the
same moment again, and the app shows you which lines will go back and which
will not before it changes anything. The ones that cannot go back are listed
so you can make them again by hand.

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
computer…") and keep the window in view while it runs.

If you are trying the app on Windows or Linux, that report is the most useful
thing to put in an
[issue](https://github.com/rylincoln/plainview/issues): so far it has only
been run on Macs.

## Status

Version 0.3.1 is the first release, and it is for Macs with Apple Silicon.

- Everything described above is built and covered by automated tests, which
  pass on Linux, Windows and macOS.
- Lining up, transcribing and exporting have been run on real recordings on
  a Mac with Apple Silicon from the command line, and the app has been used
  there run from its source.
- The disk image of 0.3.1 was built and tested on such a Mac, but nobody had
  installed it and worked through a whole case in it when it was published.
  That check, `docs/release-checklist.md`, is still to be done.
- On Windows, Linux and Intel Macs nothing has been tried by hand, playback
  included. They have the 0.2.0 test build only.

Reports of what works and what does not, on any system, are the most useful
thing you can send.

## Why this exists

I wrote this after a long encounter with police of my own. Afterwards I
requested every recording of it, and what came back was several long video
files from different cameras, with no way to watch them side by side and no
way to search what was said. I wanted something simple: play all the cameras
in step on one timeline, read and search a transcript, and note the moments
that matter with exact times.

My own case was minor. Other people have far more riding on footage like
this, and most of them are not programmers, so this is released as free
open-source software that runs entirely on your own computer. Your videos
stay where they are and are never changed, and none of your videos, sound or
transcripts is ever sent anywhere.

## Building from source

Needs Rust (the version is pinned in `rust-toolchain.toml`), `ffmpeg` and
`ffprobe`, and `cmake` with a C++ compiler (the speech engine, whisper.cpp,
is built from source). The tests make their own media with ffmpeg:

    cargo test --workspace

The app also needs Node, pnpm (the version is pinned in `package.json`) and,
on Linux, the WebKitGTK development packages listed in
`.github/workflows/ci.yml`:

    pnpm install
    pnpm typecheck && pnpm test
    pnpm tauri dev

Run from source like this, the app needs `ffmpeg` and `ffprobe`, either
installed for the whole computer or in a folder chosen under Settings. An
installed app brings its own.

The playback check can be started from a terminal too, and prints its report
there:

    pnpm tauri build --no-bundle
    ./target/release/plainview-app --self-test

## Releases and installers

A release holds one file, the disk image for Macs with Apple Silicon, with
its SHA-256 checksum in `SHA256SUMS.txt`. It is built and checked on such a
Mac with `scripts/release-macos.sh`, not on GitHub. The intent is that a
person installs that very file and works through `docs/release-checklist.md`
before it is published; 0.3.1 went out before that check was done, and its
release notes say so.

The app carries `ffmpeg` and `ffprobe`, so nothing else needs installing.
They are separate programs under the LGPL; `THIRD-PARTY.md` says where each
build comes from.

### Test builds for other systems

For Windows 10 and 11 there is a setup program, for Intel Macs a disk image,
and for Linux a `.deb`, `.rpm` and AppImage. The `release` workflow on GitHub
Actions builds each one after the whole test suite has passed on that system,
and starts each installed app once to check that it finds the ffmpeg inside
it. That is all a machine can check: whether video plays well on a given
computer is for a person to see, and nobody has yet. The newest ones
published are 0.2.0.

They are not signed either, so each system warns before running one:

- **Windows:** "Windows protected your PC". Choose "More info", then "Run
  anyway". On Windows 10 the setup program may download Microsoft's WebView2,
  which Windows 11 already has.
- **Intel Mac:** as for the release, "Open Anyway" under Privacy & Security.
- **Linux:** make the AppImage runnable first (`chmod +x`).

The workflow runs on a version tag, when started by hand from the Actions
page, and on any push that changes it or `scripts/`. It attaches the
installers to the run and makes no release. To publish a test build, take the
files from a run and make the release by hand (`gh run download`, then
`gh release create --prerelease`).

### Making a release

Done on a Mac with Apple Silicon. Needs `gh`, signed in.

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

The script never sets a version, makes or pushes a tag, or publishes.

- If the check finds something that has to be fixed first, fix it, move the
  tag to the new commit, and run `sh scripts/release-macos.sh --draft
  --replace`, which makes the draft again from the new build.
- Once a release is published, a fix is a new version.
- Adding `--built` to `--draft` skips the tests and the build and uses the
  file an earlier run already made of the same commit, for when only the
  last step failed.

To build an installer on your own computer without the script, fetch ffmpeg
first (`node scripts/fetch-ffmpeg.mjs`, or `sh scripts/build-ffmpeg-macos.sh`
on a Mac), then:

    pnpm tauri build --config crates/app/tauri.release.conf.json

To move to a newer ffmpeg, change the pinned build and checksums at the top
of those two scripts.

### Signing

Nothing is signed yet. Signing on macOS is wired in the workflow but has
never been tried: it passes Tauri's signing variables (`APPLE_CERTIFICATE`,
`APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`,
`APPLE_PASSWORD`, `APPLE_TEAM_ID`) from repository secrets of the same names
when they exist. The release script does not sign. Expect the two ffmpeg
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
`--what` is a video's id (its `id` in the case's `case.json`), `all` or
`flags`; the file must end in `.txt`, `.pdf` or, for flags, `.csv`, and be
outside the case folder:

    cargo run --release -p plainview-cli -- export --case <case-dir> --what <video-id>|all|flags --to <file>

Check the case's offsets against a reference JSON file, which lists
`cameras` with a `file` name and an `offset` in seconds. It exits 0 only if
every camera is matched and within the tolerance (0.05 s unless given):

    cargo run --release -p plainview-cli -- compare --case <case-dir> --reference <sync.json> [--tolerance <seconds>]

## Licence

Apache-2.0; see `LICENSE`. ffmpeg, which comes inside the installed app, is a
separate program under the LGPL; see `THIRD-PARTY.md`.
