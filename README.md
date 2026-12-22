# Plainview

Puts video recordings of the same event from several cameras on one shared timeline.

Status: early development.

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

Needs Rust (the version is pinned in `rust-toolchain.toml`) and `ffmpeg`.

    cargo test --workspace

## Running the app

Needs Node, pnpm (the version is pinned in `package.json`) and, on Linux, the
WebKitGTK development packages listed in `.github/workflows/ci.yml`.

    pnpm install
    pnpm tauri dev

The app needs `ffmpeg` and `ffprobe`, either installed for the whole computer
or in a folder chosen under Settings.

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

Check the case's offsets against a reference JSON file, which lists
`cameras` with a `file` name and an `offset` in seconds. It exits 0 only if
every camera is matched and within the tolerance (0.05 s unless given):

    cargo run --release -p plainview-cli -- compare --case <case-dir> --reference <sync.json> [--tolerance <seconds>]
